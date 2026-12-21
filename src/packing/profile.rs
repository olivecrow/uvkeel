//! Vertical interval unions, conservative triangle rasterization and cavity queries.
use super::shape::PreparedChart;
use glam::DVec2;
use smallvec::SmallVec;
pub(super) type ColumnBands = SmallVec<[(f64, f64); 2]>;
pub(super) fn merge_interval(bands: &mut ColumnBands, mut lo: f64, mut hi: f64) {
    let mut start = bands.len();
    while start > 0 && bands[start - 1].1 >= lo {
        start -= 1
    }
    let mut end = start;
    while end < bands.len() && bands[end].0 <= hi {
        lo = lo.min(bands[end].0);
        hi = hi.max(bands[end].1);
        end += 1
    }
    if start == end {
        bands.insert(start, (lo, hi))
    } else {
        bands[start] = (lo, hi);
        bands.drain(start + 1..end);
    }
}
#[derive(Default)]
pub(super) struct ColumnProfile {
    pub bands: Vec<ColumnBands>,
    pub low: Vec<f64>,
    pub height: f64,
}
#[derive(Clone, Copy)]
pub(super) struct Raster {
    pub pitch: f64,
    pub gap: f64,
    pub boxes: bool,
}
impl ColumnProfile {
    pub fn raster(
        &mut self,
        shape: &PreparedChart,
        turn: usize,
        scale: f64,
        Raster { pitch, gap, boxes }: Raster,
        // Pins can start between raster columns. Include the sub-column
        // displacement in every projected triangle before clipping.
        x_offset: f64,
    ) {
        let size = shape.size * scale;
        let (width, height) = if turn.is_multiple_of(2) {
            (size.x, size.y)
        } else {
            (size.y, size.x)
        };
        self.height = height + gap;
        let width = width + x_offset;
        if (width + gap) / pitch > 4096.000001 {
            self.low.clear();
            return;
        }
        let column_count = ((width + gap) / pitch - 1e-10).ceil().max(1.) as usize;
        self.bands.resize_with(column_count, ColumnBands::new);
        for b in &mut self.bands {
            b.clear()
        }
        if boxes || shape.solid() {
            for b in &mut self.bands {
                b.push((0., height + gap))
            }
        } else {
            let project = |v: DVec2| {
                let a = v * scale;
                let projected = match turn {
                    0 => a,
                    1 => DVec2::new(size.y - a.y, a.x),
                    2 => size - a,
                    _ => DVec2::new(a.y, size.x - a.x),
                };
                projected + DVec2::X * x_offset
            };
            for triangle in shape.points.chunks_exact(3) {
                let (mut a, mut b, mut c) = (
                    project(triangle[0]),
                    project(triangle[1]),
                    project(triangle[2]),
                );
                if a.x > b.x {
                    std::mem::swap(&mut a, &mut b)
                }
                if b.x > c.x {
                    std::mem::swap(&mut b, &mut c)
                }
                if a.x > b.x {
                    std::mem::swap(&mut a, &mut b)
                }
                let slope = |u: DVec2, v: DVec2| {
                    if u.x == v.x {
                        0.
                    } else {
                        (v.y - u.y) / (v.x - u.x)
                    }
                };
                let (ac, ab, bc) = (slope(a, c), slope(a, b), slope(b, c));
                for i in
                    (a.x / pitch) as usize..column_count.min(((c.x + gap) / pitch) as usize + 1)
                {
                    let left = a.x.max(i as f64 * pitch - gap);
                    let right = c.x.min((i + 1) as f64 * pitch);
                    let y0 = a.y + (left - a.x) * ac;
                    let y1 = a.y + (right - a.x) * ac;
                    let y2 = if left < b.x {
                        a.y + (left - a.x) * ab
                    } else {
                        b.y + (left - b.x) * bc
                    };
                    let y3 = if right > b.x {
                        b.y + (right - b.x) * bc
                    } else {
                        a.y + (right - a.x) * ab
                    };
                    let mut lo = y0.min(y1).min(y2).min(y3);
                    let mut hi = y0.max(y1).max(y2).max(y3);
                    if left <= b.x && right >= b.x {
                        lo = lo.min(b.y);
                        hi = hi.max(b.y)
                    }
                    if left <= a.x {
                        lo = lo.min(a.y);
                        hi = hi.max(a.y)
                    }
                    if right >= c.x {
                        lo = lo.min(c.y);
                        hi = hi.max(c.y)
                    }
                    merge_interval(&mut self.bands[i], lo, hi + gap);
                }
            }
        }
        self.low.clear();
        self.low.extend(
            self.bands
                .iter()
                .map(|b| b.first().map_or(f64::INFINITY, |v| v.0)),
        );
    }
}

// Tight loops over disjoint lanes let LLVM vectorize without requiring
// any target-specific instructions. Stop early on an unusable column.
pub(super) fn skyline_clearance(top: &[f64], low: &[f64], limit: f64) -> f64 {
    let (full_top, rest_top) = top.as_chunks::<4>();
    let (full_low, rest_low) = low.as_chunks::<4>();
    let mut lanes = [0.; 4];
    for (upper, lower) in full_top.iter().zip(full_low) {
        for i in 0..4 {
            let height = upper[i] - lower[i];
            if height > lanes[i] {
                lanes[i] = height
            }
        }
        // Combine lane predicates without short-circuiting the reduction.
        if lanes
            .iter()
            .fold(false, |blocked, &v| blocked | (v >= limit))
        {
            return f64::INFINITY;
        }
    }
    let mut clearance = lanes.into_iter().fold(0., f64::max);
    for (upper, lower) in rest_top.iter().zip(rest_low) {
        clearance = clearance.max(upper - lower);
    }
    clearance
}
// Advance to the end of a forbidden interval, starting with the lowest open gap.
pub(super) fn find_cavity_y(
    columns: &[ColumnBands],
    profile: &ColumnProfile,
    limit: f64,
    mut y: f64,
) -> f64 {
    for _ in 0..8 {
        let old = y;
        for (col, bands) in columns.iter().zip(&profile.bands) {
            if col
                .last()
                .is_none_or(|b| b.1 <= y + bands.first().map_or(0., |b| b.0))
            {
                continue;
            }
            for &(lo, hi) in bands {
                let mut j = col.partition_point(|&(_, end)| end <= lo + y + 1e-9);
                while j < col.len() && col[j].0 < hi + y - 1e-9 {
                    y = col[j].1 - lo;
                    if y >= limit {
                        return f64::INFINITY;
                    }
                    j += 1
                }
            }
        }
        if old == y {
            return y;
        }
    }
    f64::INFINITY
}

// Search from the old height in both directions. A cavity below the old
// chart can be much closer than the first one above, or the bottom shelf.
pub(super) fn closest_cavity_y(
    columns: &[ColumnBands],
    profile: &ColumnProfile,
    preferred: f64,
    max_y: f64,
) -> Option<f64> {
    let mut y = preferred.clamp(0., max_y);
    let above = find_cavity_y(columns, profile, max_y + 1e-9, y);
    if above == y {
        return Some(y);
    }
    let best = above.is_finite().then_some(above);
    for _ in 0..8 {
        let old = y;
        for (col, bands) in columns.iter().zip(&profile.bands) {
            for &(lo, hi) in bands {
                let mut j = col.partition_point(|&(start, _)| start < hi + y - 1e-9);
                while j > 0 && col[j - 1].1 > lo + y + 1e-9 {
                    j -= 1;
                    y = col[j].0 - hi;
                    if y < 0. || preferred - y >= above - preferred {
                        return best;
                    }
                }
            }
        }
        if y == old {
            return Some(y);
        }
    }
    best
}

#[test]
fn closest_gap_can_be_above_or_below_the_previous_height() {
    let col = ColumnBands::from_slice(&[(0., 3.), (9., 12.), (17., 19.)]);
    let profile = ColumnProfile {
        bands: vec![ColumnBands::from_slice(&[(0., 2.)])],
        low: vec![0.],
        height: 2.,
    };
    let at = |y| closest_cavity_y(std::slice::from_ref(&col), &profile, y, 18.);
    assert_eq!(at(8.), Some(7.));
    assert_eq!(at(11.), Some(12.));
    assert_eq!(at(5.), Some(5.));
    assert_eq!(at(16.), Some(15.));
    assert_eq!(at(-1.), Some(3.));
}

#[test]
fn skyline_matches_scalar_including_tails_and_empty_columns() {
    let top = [3., 1., 6., 0., 11., 2., 9., 10., 33., 0., 41.];
    let low = [1., 3., 2., 1., f64::INFINITY, 0., 1., 1., 2., 8., 9.];
    for n in 1..=top.len() {
        let exact = (0..n).map(|i| top[i] - low[i]).fold(0., f64::max);
        assert_eq!(
            skyline_clearance(&top[..n], &low[..n], f64::INFINITY),
            exact
        );
        assert!(skyline_clearance(&top[..n], &low[..n], exact) >= exact);
    }
}

#[test]
fn interval_union_keeps_only_real_holes() {
    let mut bands = ColumnBands::new();
    for (a, b) in [(8., 10.), (1., 3.), (2., 4.), (5., 7.), (4., 5.)] {
        merge_interval(&mut bands, a, b);
    }
    assert_eq!(bands.as_slice(), [(1., 7.), (8., 10.)]);
}
