//! Pixel-center coverage on a bottom-left atlas. Ranges are half open.
//! Rasterize actual triangle spans so holes and concave boundaries survive.
use crate::{
    MAX_TRIANGLES, check_cancel,
    error::{Result, UvError},
};
use glam::DVec2;
use std::{collections::BTreeMap, sync::atomic::AtomicBool};

#[derive(Debug)]
pub struct Coverage {
    /// [y, x_begin, x_end] sorted by row and then x.
    pub runs: Vec<[u32; 3]>,
    pub texels: u64,
}
/// Input coordinates are destination pixels. Clip only at the atlas edges.
pub fn coverage(points: &[DVec2], size: [u32; 2], token: &AtomicBool) -> Result<Coverage> {
    check_cancel(token)?;
    if !points.len().is_multiple_of(3)
        || !(3..=3 * MAX_TRIANGLES).contains(&points.len())
        || size.iter().any(|n| !(1..=32768).contains(n))
        || points.iter().any(|p| !p.is_finite())
    {
        return Err(UvError::InvalidInput);
    }
    let center = |v: f64, axis: usize| ((v - 0.5).ceil() as u32).min(size[axis]);
    let mut rows = BTreeMap::<u32, Vec<[u32; 2]>>::new();
    for (index, t) in points.chunks_exact(3).enumerate() {
        if index % 1024 == 0 {
            check_cancel(token)?
        }
        let mut v = [t[0], t[1], t[2]];
        v.sort_unstable_by(|a, b| a.y.total_cmp(&b.y));
        let [a, b, c] = v;
        let cross = |p: DVec2, q: DVec2, y: f64| p.x + (q.x - p.x) * ((y - p.y) / (q.y - p.y));
        for y in center(a.y, 1)..center(c.y, 1) {
            let cy = y as f64 + 0.5;
            let x = cross(a, c, cy);
            let u = if cy < b.y {
                cross(a, b, cy)
            } else {
                cross(b, c, cy)
            };
            let lo = center(x.min(u), 0);
            let hi = center(x.max(u), 0);
            if hi > lo {
                rows.entry(y).or_default().push([lo, hi])
            }
        }
    }
    let mut runs = Vec::new();
    let mut texels = 0;
    for (y, mut intervals) in rows {
        intervals.sort_unstable();
        let [mut lo, mut hi] = intervals[0];
        for &[left, right] in &intervals[1..] {
            if left > hi {
                runs.push([y, lo, hi]);
                texels += u64::from(hi - lo);
                lo = left
            }
            hi = hi.max(right);
        }
        runs.push([y, lo, hi]);
        texels += u64::from(hi - lo);
    }
    Ok(Coverage { runs, texels })
}

/// Proximity between valid texels in different charts. The radius counts empty
/// pixel cells along the larger axis. Inputs must be disjoint sorted runs.
pub fn texel_neighbors(
    runs: &[Vec<[u32; 3]>],
    radius: u32,
    token: &AtomicBool,
) -> Result<Vec<std::collections::BTreeSet<usize>>> {
    check_cancel(token)?;
    if radius > 256 || runs.len() > crate::MAX_CHARTS {
        return Err(UvError::InvalidInput);
    }
    let mut out = vec![std::collections::BTreeSet::new(); runs.len()];
    let mut rows = BTreeMap::new();
    for (chart, r) in runs.iter().enumerate() {
        for &[y, left, right] in r {
            if left >= right || right > 32768 || y >= 32768 {
                return Err(UvError::InvalidInput);
            }
            rows.entry(y)
                .or_insert_with(Vec::new)
                .push((left, right, chart))
        }
    }
    for row in rows.values_mut() {
        row.sort_unstable()
    }
    for (&y, a) in &rows {
        check_cancel(token)?;
        for (&z, b) in rows.range(y..=y + radius + 1) {
            let mut first = 0;
            for &(lo, hi, i) in a {
                while first < b.len() && b[first].1 + radius < lo {
                    first += 1
                }
                for &(start, _, j) in &b[first..] {
                    if start > hi + radius {
                        break;
                    }
                    if i != j && (y != z || start >= hi) {
                        out[i].insert(j);
                        out[j].insert(i);
                    }
                }
            }
        }
    }
    Ok(out)
}

/// Principal axis of the triangle area (not vertex samples). Direction is
/// unsigned. Symmetric regions do not have a unique major axis.
pub fn major_axis(points: &[DVec2]) -> Option<DVec2> {
    let mut area = 0.;
    let mut moment = DVec2::ZERO;
    let mut second = DVec2::ZERO;
    let center = *points.first()?;
    if !points.len().is_multiple_of(3) {
        return None;
    }
    for t in points.chunks_exact(3) {
        let [a, b, c] = [t[0] - center, t[1] - center, t[2] - center];
        let w = (b - a).perp_dot(c - a).abs();
        let s = a + b + c;
        area += w;
        moment += s * (w / 3.);
        // Complex square stores (U² - V², 2UV).
        second += (a.rotate(a) + b.rotate(b) + c.rotate(c) + s.rotate(s)) * (w / 12.);
    }
    if area <= 0. {
        return None;
    }
    moment /= area;
    let m = second / area - moment.rotate(moment);
    if !m.is_finite() || m.length() <= 1e-12 * (second.length() / area + moment.length_squared()) {
        return None;
    }
    Some(DVec2::from_angle(0.5 * m.y.atan2(m.x)))
}
