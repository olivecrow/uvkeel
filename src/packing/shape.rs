//! Weighted local coordinates, hull alignment and extent-limited rotation.
use crate::{
    error::{Result, UvError},
    types::{Placement, RotationMode, UvChart},
    validation::collapsed,
};
use glam::DVec2;

fn convex_hull(points: &[DVec2]) -> Vec<DVec2> {
    let mut sorted = points.to_vec();
    sorted.sort_unstable_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    sorted.dedup();
    let mut hull: Vec<DVec2> = vec![];
    for reverse in [false, true] {
        let start = hull.len();
        for &point in &sorted {
            while hull.len() >= start + 2 {
                let a = hull[hull.len() - 2];
                let b = hull[hull.len() - 1];
                if (b - a).perp_dot(point - a) > 0. {
                    break;
                }
                hull.pop();
            }
            hull.push(point);
        }
        hull.pop();
        if !reverse {
            sorted.reverse()
        }
    }
    hull
}

fn rotated_bounds(hull: &[DVec2], rotation: DVec2) -> (DVec2, DVec2) {
    let mut min = DVec2::INFINITY;
    let mut max = DVec2::NEG_INFINITY;
    for &point in hull {
        let rotated = rotation.rotate(point);
        min = min.min(rotated);
        max = max.max(rotated);
    }
    (min, max - min)
}

pub(super) struct PreparedChart {
    pub rotation: RotationMode,
    pub points: Vec<DVec2>,
    hull: Vec<DVec2>,
    rot: DVec2,
    min: DVec2,
    pub size: DVec2,
    pub area: f64,
}
impl PreparedChart {
    pub fn new(chart: &UvChart, rotation: RotationMode) -> Result<Self> {
        if chart.points.len() < 3
            || !chart.points.len().is_multiple_of(3)
            || chart.weight <= 0.
            || !chart.weight.is_finite()
        {
            return Err(UvError::InvalidInput);
        }
        let mut points: Vec<_> = chart
            .points
            .iter()
            .map(|&p| (p - chart.points[0]) * chart.weight)
            .collect();
        let mut area = 0.;
        for triangle in points.chunks_exact(3) {
            let [a, b, c] = [triangle[0], triangle[1], triangle[2]];
            let twice = (b - a).perp_dot(c - a).abs();
            if !twice.is_finite() {
                return Err(UvError::InvalidInput);
            }
            if collapsed([a, b, c], twice) {
                return Err(UvError::DegenerateGeometry);
            }
            area += twice * 0.5;
        }
        // Fixed and quarter-turn groups are rebuilt for each pixel-gap
        // proposal. Their axis-aligned bounds need no convex hull or sort.
        let mut hull = if rotation == RotationMode::Auto {
            convex_hull(&points)
        } else {
            Vec::new()
        };
        let mut rot = DVec2::X;
        let (mut min, mut size) =
            rotated_bounds(if hull.is_empty() { &points } else { &hull }, rot);
        if rotation == RotationMode::Auto {
            // Sample hull edge orientations for the minimum-area box.
            for i in (0..hull.len()).step_by((hull.len() / 256).max(1)) {
                let edge = (hull[(i + 1) % hull.len()] - hull[i]).normalize();
                let candidate = DVec2::new(edge.x, -edge.y);
                let (low, extent) = rotated_bounds(&hull, candidate);
                if extent.x * extent.y < size.x * size.y * 0.999999 {
                    (rot, min, size) = (candidate, low, extent);
                }
            }
        }
        for point in points.iter_mut().chain(&mut hull) {
            *point = (rot.rotate(*point) - min).max(DVec2::ZERO);
        }
        Ok(Self {
            rotation,
            points,
            hull,
            rot: rot * chart.weight,
            min,
            size,
            area,
        })
    }
    pub fn solid(&self) -> bool {
        self.area >= self.size.x * self.size.y * 0.99999999
    }

    /// Only extreme points affect the extent. Transform the triangle soup
    /// once, after choosing the best angle.
    pub fn align_diagonal(
        &mut self,
        fit: impl Fn(DVec2) -> f64,
        mut check: impl FnMut() -> Result<()>,
    ) -> Result<()> {
        let mut best = fit(self.size);
        let mut winner = None;
        for degrees in 1..90 {
            check()?;
            let rotation = DVec2::from_angle((degrees as f64).to_radians());
            let (min, size) = rotated_bounds(&self.hull, rotation);
            let scale = fit(size);
            if scale > best {
                best = scale;
                winner = Some((rotation, min, size))
            }
        }
        if let Some((rotation, min, size)) = winner {
            for p in self.points.iter_mut().chain(&mut self.hull) {
                *p = rotation.rotate(*p) - min
            }
            self.size = size;
            self.min = rotation.rotate(self.min) + min;
            self.rot = rotation.rotate(self.rot);
        }
        Ok(())
    }
    pub(super) fn place(&self, turn: usize, scale: f64, xy: DVec2) -> Placement {
        let rotation = [DVec2::X, DVec2::Y, DVec2::NEG_X, DVec2::NEG_Y][turn];
        let shift = [
            DVec2::ZERO,
            DVec2::new(self.size.y, 0.),
            self.size,
            DVec2::new(0., self.size.x),
        ][turn];
        Placement {
            scaled_rot: rotation.rotate(self.rot) * scale,
            offset: xy + (shift - rotation.rotate(self.min)) * scale,
        }
    }
}

#[test]
fn diagonal_extent_uses_only_extreme_vertices() {
    let mut points = vec![];
    for i in 0..1000 {
        let left = DVec2::X * i as f64;
        let right = left + DVec2::X;
        points.extend([
            left,
            right,
            right + DVec2::Y,
            left,
            right + DVec2::Y,
            left + DVec2::Y,
        ]);
    }
    let mut shape =
        PreparedChart::new(&UvChart { points, weight: 1. }, RotationMode::Auto).unwrap();
    assert_eq!(shape.hull.len(), 4);
    shape
        .align_diagonal(|extent| 1. / extent.max_element(), || Ok(()))
        .unwrap();
    assert!(shape.size.max_element() < 708.);
    assert!(
        shape
            .points
            .iter()
            .all(|p| p.cmpge(DVec2::ZERO).all() && p.cmple(shape.size).all())
    );
}
