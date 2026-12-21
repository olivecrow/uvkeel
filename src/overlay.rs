//! Inspect existing UV edges at native texture resolution. No texture I/O here.
use crate::{
    MAX_TRIANGLES, check_cancel,
    error::{Result, UvError},
};
use glam::DVec2;
use std::{collections::HashMap, sync::atomic::AtomicBool};

pub const MAX_PIXELS: usize = 8192 * 8192;
pub const MAX_SIDE: u32 = 32768;
pub const MAX_WIDTH: u32 = 64;
pub const MAX_ABS_UV: f64 = 1_000_000.;
pub const MAX_SAMPLES: usize = 256_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edges {
    Boundary,
    All,
}

/// Return top-down coverage bytes, or None if the sample limit was reached.
/// Three normalized, bottom-left UV pairs per face. A shared edge is interior
/// only within a chart, with matching endpoint welds and faces on both sides.
pub fn edge_mask(
    corners: &[[f64; 2]],
    chart_ids: &[i32],
    weld_groups: Option<&[u32]>,
    size: [u32; 2],
    width_px: u32,
    edges: Edges,
    token: &AtomicBool,
) -> Result<Option<Vec<u8>>> {
    check_cancel(token)?;
    if !(1..=MAX_TRIANGLES).contains(&chart_ids.len())
        || chart_ids.len() * 3 != corners.len()
        || chart_ids.iter().any(|&id| id < 0)
        || weld_groups.is_some_and(|g| g.len() != corners.len())
        || size.iter().any(|s| !(1..=MAX_SIDE).contains(s))
        || size[0] as usize * size[1] as usize > MAX_PIXELS
        || !(1..=MAX_WIDTH).contains(&width_px)
        || corners
            .iter()
            .flatten()
            .any(|v| !v.is_finite() || v.abs() > MAX_ABS_UV)
    {
        return Err(UvError::InvalidInput);
    }

    let point = |i: usize| {
        let bits = corners[i].map(|v| if v == 0. { 0 } else { v.to_bits() });
        (bits, weld_groups.map_or(0, |g| g[i]))
    };
    let uv = |bits: [u64; 2]| DVec2::from_array(bits.map(f64::from_bits));
    let mut sides = HashMap::new();
    for (face, &id) in chart_ids.iter().enumerate() {
        if face % 4096 == 0 {
            check_cancel(token)?;
        }
        for k in 0usize..3 {
            let corner = |offset: usize| 3 * face + (k + offset) % 3;
            let [mut a, mut b] = [point(corner(0)), point(corner(1))];
            if a > b {
                std::mem::swap(&mut a, &mut b);
            }
            let c = DVec2::from_array(corners[corner(2)]);
            let cross = (uv(b.0) - uv(a.0)).perp_dot(c - uv(a.0));
            let side = u8::from(cross > 0.) | (u8::from(cross < 0.) << 1);
            *sides.entry((id, a, b)).or_insert(0) |= side;
        }
    }

    let scale = DVec2::new(size[0] as f64, size[1] as f64);
    let mut mask = vec![0; size[0] as usize * size[1] as usize];
    let mut budget = MAX_SAMPLES;
    for ((_, a, b), side) in sides {
        if side == 3 && edges == Edges::Boundary {
            continue;
        }
        check_cancel(token)?;
        if let Some([a, b]) = clip(uv(a.0), uv(b.0))
            && !stroke(&mut mask, size, a * scale, b * scale, width_px, &mut budget)
        {
            return Ok(None);
        }
    }
    Ok(Some(mask))
}

// Intersect the segment with the tile. Clamping each vertex independently
// would invent lines along the border and move the entry and exit points.
fn clip(a: DVec2, b: DVec2) -> Option<[DVec2; 2]> {
    let delta = b - a;
    let (mut lo, mut hi) = (0_f64, 1_f64);
    for i in 0..2 {
        if delta[i] == 0. {
            if !(0.0..=1.0).contains(&a[i]) {
                return None;
            }
        } else {
            let t0 = -a[i] / delta[i];
            let t1 = (1. - a[i]) / delta[i];
            lo = lo.max(t0.min(t1));
            hi = hi.min(t0.max(t1));
        }
    }
    (lo <= hi).then(|| [a + lo * delta, a + hi * delta])
}

// Scan along the longer axis. The cross-section of the stroke fits within
// sqrt(2) * radius on the other axis, even on the steepest diagonal.
fn stroke(
    mask: &mut [u8],
    size: [u32; 2],
    a: DVec2,
    b: DVec2,
    width: u32,
    budget: &mut usize,
) -> bool {
    let d = b - a;
    let major = usize::from(d.y.abs() > d.x.abs());
    let minor = 1 - major;
    let reach = (width as f64 + 1.) * 0.5;
    let span = |lo: f64, hi: f64, axis: usize| {
        (lo.floor() as u32).min(size[axis])..(hi.ceil() as u32).min(size[axis])
    };
    let length2 = d.length_squared();
    let range = span(
        a[major].min(b[major]) - reach,
        a[major].max(b[major]) + reach,
        major,
    );
    for i in range {
        let x = i as f64 + 0.5;
        let t = if d[major] == 0. {
            0.
        } else {
            ((x - a[major]) / d[major]).clamp(0., 1.)
        };
        let y = a[minor] + t * d[minor];
        let r = reach * std::f64::consts::SQRT_2;
        let band = span(y - r, y + r, minor);
        if band.len() > *budget {
            return false;
        }
        *budget -= band.len();
        for j in band {
            let [u, v] = if major == 0 { [i, j] } else { [j, i] };
            let p = DVec2::new(u as f64 + 0.5, v as f64 + 0.5) - a;
            let closest = if length2 == 0. {
                0.
            } else {
                (p.dot(d) / length2).clamp(0., 1.)
            };
            let coverage = (reach - (p - closest * d).length()).clamp(0., 1.);
            let index = ((size[1] - 1 - v) * size[0] + u) as usize;
            // At joins, stacks and shared edges, apply opacity just once.
            mask[index] = mask[index].max((coverage * 255.).round() as u8);
        }
    }
    true
}
