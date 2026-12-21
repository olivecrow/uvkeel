//! Pixel-space operations, shared by standalone editing and tiling.
use super::topology::{continuous, next};
use super::{Align, MapOptions, MapResult, Result, Stack, Topology, TrimAxis, TrimFit};
use crate::{check_cancel, error::UvError};
use glam::DVec2;
use smallvec::SmallVec;
use std::{collections::HashMap, sync::atomic::AtomicBool};

pub(super) fn charts(ids: &[i32]) -> Vec<Vec<usize>> {
    let mut result = vec![vec![]; (ids.iter().copied().max().unwrap_or(-1) + 1) as usize];
    for (i, &id) in ids.iter().enumerate() {
        if id >= 0 {
            result[id as usize].push(i)
        }
    }
    result
}
fn corners(chart: &[usize]) -> impl Iterator<Item = usize> + '_ {
    chart.iter().flat_map(|&i| 3 * i..3 * i + 3)
}
pub(super) fn world_up(t: &Topology, chart: &[usize], uv: &[DVec2]) -> DVec2 {
    height_rotation(t, chart, uv).unwrap_or(DVec2::X)
}
fn height_rotation(t: &Topology, chart: &[usize], uv: &[DVec2]) -> Option<DVec2> {
    // Gradient of world height in UV space, integrated over chart triangles.
    let mut up = DVec2::ZERO;
    for &i in chart {
        let [a, b, c] = t.mesh.faces[i].p.map(|p| p.y);
        let u = uv[3 * i + 1] - uv[3 * i];
        let v = uv[3 * i + 2] - uv[3 * i];
        up += ((c - a) * u - (b - a) * v).perp() * u.perp_dot(v).signum();
    }
    up.try_normalize().map(|q| DVec2::new(q.y, q.x))
}

pub(super) fn bounds(chart: &[usize], uv: &[DVec2]) -> (DVec2, DVec2) {
    corners(chart).fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(lo, hi), e| {
        (lo.min(uv[e]), hi.max(uv[e]))
    })
}
fn rotate_to_x(u: DVec2) -> DVec2 {
    DVec2::new(u.x, -u.y).try_normalize().unwrap_or(DVec2::X)
}
#[derive(Clone, Copy)]
pub(super) struct Surface<'a> {
    pub topology: Option<&'a Topology>,
    pub boundary: Option<&'a [bool]>,
}
fn is_boundary(surface: Surface<'_>, out: &MapResult, e: usize) -> bool {
    if let Some(boundary) = surface.boundary {
        return boundary[e];
    }
    let Some(t) = surface.topology else {
        return true;
    };
    let Some((j, k)) = t.mesh.faces[e / 3].neighbor(e % 3) else {
        return true;
    };
    !continuous(out, e, j * 3 + k)
}

// Monotone hull followed by four rotating support points.
fn min_box(chart: &[usize], uv: &[DVec2]) -> DVec2 {
    let mut points: Vec<_> = corners(chart).map(|i| uv[i]).collect();
    points.sort_unstable_by(|p, q| p.x.total_cmp(&q.x).then(p.y.total_cmp(&q.y)));
    points.dedup();
    if points.len() < 2 {
        return DVec2::X;
    }
    let mut hull: Vec<DVec2> = vec![];
    for _ in 0..2 {
        let base = hull.len();
        for &p in &points {
            while hull.len() >= base + 2 {
                let n = hull.len();
                if (hull[n - 1] - hull[n - 2]).perp_dot(p - hull[n - 1]) > 0. {
                    break;
                }
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
        points.reverse();
    }
    let mut best = f64::INFINITY;
    let mut rotation = DVec2::X;
    let mut support = [0; 4];
    let n = hull.len();
    for i in 0..n {
        let u = (hull[(i + 1) % n] - hull[i]).normalize();
        let dirs = [u, u.perp(), -u, -u.perp()];
        let d: [f64; 4] = std::array::from_fn(|j| {
            let dot = |k: usize| hull[k].dot(dirs[j]);
            let k = &mut support[j];
            if i == 0 {
                *k = (0..n).max_by(|&a, &b| dot(a).total_cmp(&dot(b))).unwrap()
            }
            while dot((*k + 1) % n) > dot(*k) {
                *k = (*k + 1) % n
            }
            dot(*k)
        });
        let area = (d[0] + d[2]) * (d[1] + d[3]);
        if area < best {
            best = area;
            rotation = rotate_to_x(u)
        }
    }
    rotation
}
pub(super) struct Band {
    lo: DVec2,
    hi: DVec2,
    tile: Option<usize>,
}
impl Band {
    pub(super) fn new(c: &MapOptions, rect: [f64; 4]) -> Result<Self> {
        let [u, v, x, y] = rect;
        if !rect.into_iter().all(|z| (0.0..=1.).contains(&z)) || c.trim_inset_px < 0. {
            return Err(UvError::TrimOutOfBounds);
        }
        let tile = match c.trim_fit {
            TrimFit::TileU if u != 0. || x != 1. => {
                return Err(UvError::TrimOutOfBounds);
            }
            TrimFit::TileV if v != 0. || y != 1. => {
                return Err(UvError::TrimOutOfBounds);
            }
            TrimFit::TileU => Some(0),
            TrimFit::TileV => Some(1),
            _ => None,
        };
        let mut inset = DVec2::splat(c.trim_inset_px);
        if let Some(k) = tile {
            inset[k] = 0.
        }
        let size = c.size();
        let mut lo = DVec2::new(u, v) * size + inset;
        let mut hi = DVec2::new(x, y) * size - inset;
        // Inset edges must survive the normalized Float32 export.
        for k in 0..2 {
            if inset[k] > 0. {
                let lower = lo[k] / size[k];
                let upper = hi[k] / size[k];
                let mut a = lower as f32;
                let mut b = upper as f32;
                if f64::from(a) < lower {
                    a = a.next_up();
                }
                if f64::from(b) > upper {
                    b = b.next_down();
                }
                lo[k] = f64::from(a) * size[k];
                hi[k] = f64::from(b) * size[k];
            }
        }
        if (hi - lo).min_element() <= 0. {
            return Err(UvError::TrimOutOfBounds);
        }
        Ok(Self { lo, hi, tile })
    }
    fn fit(&self, c: &MapOptions, chart: &[usize], uv: &mut [DVec2]) -> Result<()> {
        let (lo, hi) = bounds(chart, uv);
        let mut size = hi - lo;
        if size.min_element() <= 0. {
            return Err(UvError::DegenerateGeometry);
        }
        // Orient the source longitudinal axis along the requested repeat axis.
        let turn = self
            .tile
            .is_some_and(|k| k != usize::from(c.trim_axis == TrimAxis::V));
        if turn {
            size = DVec2::new(size.y, size.x)
        }
        let ratio = (self.hi - self.lo) / size;
        let scale = match c.trim_fit {
            TrimFit::TileU => DVec2::splat(ratio.y),
            TrimFit::TileV => DVec2::splat(ratio.x),
            TrimFit::Fit => DVec2::splat(ratio.min_element()),
            TrimFit::Stretch => ratio,
        };
        let mut target = (self.lo + self.hi) * 0.5;
        if let Some(k) = self.tile {
            target[k] = self.lo[k] + 0.5 * size[k] * scale[k]
        }
        for e in corners(chart) {
            let p = uv[e] - (lo + hi) * 0.5;
            uv[e] = target + if turn { p.perp() } else { p } * scale;
        }
        Ok(())
    }
    pub(super) fn contains(&self, p: DVec2, c: &MapOptions) -> bool {
        let exported = (p / c.size()).as_vec2().as_dvec2() * c.size();
        (0..2).all(|k| {
            self.tile == Some(k)
                || ((self.lo[k] - 1e-7..=self.hi[k] + 1e-7).contains(&p[k])
                    && (c.trim_inset_px == 0. || (self.lo[k]..=self.hi[k]).contains(&exported[k])))
        })
    }
}

pub(super) fn density(t: &Topology, c: &MapOptions, chart: &[usize], uv: &[DVec2]) -> Result<f64> {
    let mut area = 0.;
    let mut measure = 0.;
    for &i in chart {
        let [a, b, d] = std::array::from_fn(|j| uv[3 * i + j]);
        area += t.mesh.faces[i].area;
        measure += 0.5 * (b - a).perp_dot(d - a).abs();
    }
    let scale = c.pixels_per_metre * (area / measure).sqrt();
    if !scale.is_finite() || scale <= 0. {
        return Err(UvError::DegenerateGeometry);
    }
    Ok(scale)
}

fn align_chart(t: Surface<'_>, c: &MapOptions, chart: &[usize], out: &mut MapResult) -> Result<()> {
    let edge = |i: usize| out.uvs[next(i)] - out.uvs[i];
    let align = match c.align {
        Align::WorldUp => {
            height_rotation(t.topology.ok_or(UvError::InvalidInput)?, chart, &out.uvs)
                .ok_or(UvError::DegenerateGeometry)?
        }
        Align::LongestEdge => rotate_to_x(
            corners(chart)
                .filter(|&e| is_boundary(t, out, e))
                .map(edge)
                .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
                .ok_or(UvError::DegenerateGeometry)?,
        ),
        Align::Bounds => min_box(chart, &out.uvs),
        _ => DVec2::X,
    };
    if align != DVec2::X {
        let (lo, hi) = bounds(chart, &out.uvs);
        let pivot = (lo + hi) * 0.5;
        for e in corners(chart) {
            out.uvs[e] = pivot + align.rotate(out.uvs[e] - pivot);
        }
    }
    let mut scale = c.scale;
    if c.normalize_density {
        scale *= density(t.topology.ok_or(UvError::InvalidInput)?, c, chart, &out.uvs)?;
    }
    if c.flip_u {
        scale.x = -scale.x
    }
    if c.flip_v {
        scale.y = -scale.y
    }
    if scale == DVec2::ONE && c.rotate_deg == 0. {
        return Ok(());
    }
    let (lo, hi) = bounds(chart, &out.uvs);
    let pivot = (lo + hi) * 0.5;
    let rotate = DVec2::from_angle(c.rotate_deg.to_radians());
    for e in corners(chart) {
        out.uvs[e] = pivot + rotate.rotate((out.uvs[e] - pivot) * scale)
    }
    Ok(())
}

const MAX_CANDIDATES: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Signature {
    triangles: usize,
    boundary: usize,
    winding: i8,
    scale: i32,
}

// A compact, chart-local copy keeps the representative independent of its
// mesh, later offsets, normalization and ID rebasing.
struct Shape {
    uv: Vec<DVec2>,
    edges: Vec<(usize, f64)>,
    longest: f64,
    signed_area: f64,
}
impl Shape {
    fn new(t: Surface<'_>, chart: &[usize], out: &MapResult) -> Option<Self> {
        let uv: Vec<_> = corners(chart).map(|e| out.uvs[e]).collect();
        let mut edges: Vec<_> = corners(chart)
            .enumerate()
            .filter(|&(_, e)| is_boundary(t, out, e))
            .map(|(i, _)| (i, uv[i].distance(uv[next(i)])))
            .collect();
        edges.sort_unstable_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        let longest = edges.last()?.1;
        let signed_area = 0.5
            * uv.chunks_exact(3)
                .map(|p| (p[1] - p[0]).perp_dot(p[2] - p[0]))
                .sum::<f64>();
        (longest.is_finite() && longest > 0. && signed_area.is_finite()).then_some(Self {
            uv,
            edges,
            longest,
            signed_area,
        })
    }

    fn signature(&self) -> Signature {
        Signature {
            triangles: self.uv.len() / 3,
            boundary: self.edges.len(),
            winding: if self.signed_area == 0. {
                0
            } else {
                self.signed_area.signum() as i8
            },
            // Log bins are relative above the matcher's one-pixel floor.
            scale: (self.longest.max(1.).ln() * 1e4).floor() as i32,
        }
    }

    fn tolerance(&self) -> f64 {
        1e-7 * self.longest.max(1.)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Correspondence {
    Rigid,
    Reflected,
    Reversed,
}

type Cell = (i64, i64);
struct PreparedRep {
    shape: Shape,
    // Index each triangle once by its centroid, independent of corner order.
    grid: HashMap<Cell, SmallVec<[usize; 1]>>,
}
impl PreparedRep {
    fn new(shape: Shape) -> Self {
        let mut rep = Self {
            grid: HashMap::with_capacity(shape.uv.len() / 3),
            shape,
        };
        for (i, tri) in rep.shape.uv.chunks_exact(3).enumerate() {
            let cell = rep.cell(tri);
            rep.grid.entry(cell).or_default().push(i);
        }
        rep
    }

    fn cell(&self, tri: &[DVec2]) -> Cell {
        let p = (tri[0] + tri[1] + tri[2]) / (6. * self.shape.tolerance());
        (p.x.floor() as i64, p.y.floor() as i64)
    }

    fn match_chart(
        &self,
        src: &Shape,
        kinds: &[Correspondence],
        attempts: &mut usize,
        token: &AtomicBool,
    ) -> Result<Option<Vec<DVec2>>> {
        let dst = &self.shape;
        let tol = src.tolerance();
        // Every boundary length can move by at most two endpoint errors.
        if src
            .edges
            .iter()
            .zip(&dst.edges)
            .any(|(a, b)| (a.1 - b.1).abs() > 2. * tol)
        {
            return Ok(None);
        }
        let a = src.edges.last().unwrap().0;
        let u = src.uv[next(a)] - src.uv[a];
        // Prefer the same local corner when several anchors are symmetric.
        let anchors = dst
            .edges
            .iter()
            .rev()
            .take_while(|e| e.1 >= src.longest - tol);
        for &(b, length) in anchors
            .clone()
            .filter(|e| e.0 == a)
            .chain(anchors.filter(|e| e.0 != a))
        {
            if (src.longest - length).abs() > tol || length == 0. {
                continue;
            }
            for &kind in kinds {
                if *attempts == 0 {
                    return Ok(None);
                }
                *attempts -= 1;
                check_cancel(token)?;
                let reversed = kind == Correspondence::Reversed;
                let reflect = |p: DVec2| {
                    if kind == Correspondence::Reflected {
                        DVec2::new(-p.x, p.y)
                    } else {
                        p
                    }
                };
                let (start, end) = if reversed { (next(b), b) } else { (b, next(b)) };
                let v = dst.uv[end] - dst.uv[start];
                let rotation = v.normalize().rotate(rotate_to_x(reflect(u)));
                let transform = |p| dst.uv[start] + rotation.rotate(reflect(p - src.uv[a]));
                let mut used = vec![false; src.uv.len() / 3];
                let mut matched = Vec::with_capacity(src.uv.len());
                // Also bound work in crowded cells of malformed charts.
                let mut probes = MAX_CANDIDATES * used.len();
                for tri in src.uv.chunks_exact(3) {
                    let points = [transform(tri[0]), transform(tri[1]), transform(tri[2])];
                    let Some((index, dest)) =
                        self.find_triangle(points, reversed, tol, &used, &mut probes)
                    else {
                        break;
                    };
                    used[index] = true;
                    matched.extend(dest);
                }
                if matched.len() == src.uv.len() {
                    return Ok(Some(matched));
                }
            }
        }
        Ok(None)
    }

    fn find_triangle(
        &self,
        points: [DVec2; 3],
        reversed: bool,
        tol: f64,
        used: &[bool],
        probes: &mut usize,
    ) -> Option<(usize, [DVec2; 3])> {
        let (x, y) = self.cell(&points);
        let uv = &self.shape.uv;
        for dx in [0, -1, 1] {
            for dy in [0, -1, 1] {
                let cell = (x.saturating_add(dx), y.saturating_add(dy));
                let Some(indices) = self.grid.get(&cell) else {
                    continue;
                };
                for &i in indices {
                    *probes = probes.checked_sub(1)?;
                    if used[i] {
                        continue;
                    }
                    for j in 3 * i..3 * i + 3 {
                        let mut dest = [uv[j], uv[next(j)], uv[next(next(j))]];
                        if reversed {
                            dest.swap(1, 2);
                        }
                        if (0..3).all(|k| dest[k].distance_squared(points[k]) <= tol * tol) {
                            return Some((i, dest));
                        }
                    }
                }
            }
        }
        None
    }
}

#[derive(Default)]
pub(super) struct StackIndex {
    reps: Vec<PreparedRep>,
    buckets: HashMap<Signature, Vec<usize>>,
}
impl StackIndex {
    fn register(&mut self, key: Signature, shape: Shape) {
        // Index the adjacent bins too, preserving insertion order even when
        // Float32 translation moves an edge across a quantization boundary.
        let index = self.reps.len();
        let mut inserted = false;
        for scale in key.scale - 1..=key.scale + 1 {
            let bucket = self.buckets.entry(Signature { scale, ..key }).or_default();
            if bucket.len() < MAX_CANDIDATES {
                bucket.push(index);
                inserted = true;
            }
        }
        if inserted {
            self.reps.push(PreparedRep::new(shape));
        }
    }

    pub(super) fn apply(
        &mut self,
        t: Surface<'_>,
        charts: &[Vec<usize>],
        out: &mut MapResult,
        mode: Stack,
        token: &AtomicBool,
    ) -> Result<()> {
        use Correspondence::*;
        if mode == Stack::None {
            return Ok(());
        }
        'charts: for chart in charts {
            check_cancel(token)?;
            let Some(src) = Shape::new(t, chart, out) else {
                continue;
            };
            let key = src.signature();
            let mut candidates = MAX_CANDIDATES;
            let mut attempts = MAX_CANDIDATES;
            let (partner, kinds): (_, &[_]) = match mode {
                Stack::Mirrored if key.winding != 0 => (
                    Signature {
                        winding: -key.winding,
                        ..key
                    },
                    &[Reflected, Reversed],
                ),
                Stack::Mirrored => (key, &[Reflected]),
                _ => (key, &[Rigid]),
            };
            // A failed mirror may be congruent to an existing same-winding
            // representative. Skip registering that copy, without moving it.
            for (lookup, tests, dedup) in [(partner, kinds, false), (key, &[Rigid][..], true)] {
                if dedup && mode != Stack::Mirrored {
                    break;
                }
                let Some(indices) = self.buckets.get(&lookup) else {
                    continue;
                };
                for &i in indices {
                    if candidates == 0 || attempts == 0 {
                        break;
                    }
                    candidates -= 1;
                    if let Some(matched) =
                        self.reps[i].match_chart(&src, tests, &mut attempts, token)?
                    {
                        if !dedup {
                            for (e, p) in corners(chart).zip(matched) {
                                out.uvs[e] = p;
                            }
                            out.intentional_stacks += 1;
                            out.stacked_charts.push(out.chart_ids[chart[0]]);
                        }
                        continue 'charts;
                    }
                }
            }
            self.register(key, src);
        }
        Ok(())
    }
}

pub(super) fn apply(
    t: Surface<'_>,
    c: &MapOptions,
    charts: &[Vec<usize>],
    out: &mut MapResult,
    stacks: &mut StackIndex,
    token: &AtomicBool,
) -> Result<()> {
    let band = c.trim_rect.map(|r| Band::new(c, r)).transpose()?;
    for chart in charts {
        check_cancel(token)?;
        align_chart(t, c, chart, out)?;
        if let Some(b) = &band {
            b.fit(c, chart, &mut out.uvs)?
        }
    }
    stacks.apply(t, charts, out, c.stack, token)?;
    offset(c, charts, out, band.as_ref())
}

fn offset(
    c: &MapOptions,
    charts: &[Vec<usize>],
    out: &mut MapResult,
    band: Option<&Band>,
) -> Result<()> {
    let delta = c.offset_px + c.offset_uv * c.size();
    if delta == DVec2::ZERO && band.is_none() {
        return Ok(());
    }
    for e in charts.iter().flat_map(|chart| corners(chart)) {
        out.uvs[e] += delta;
        if band.is_some_and(|b| !b.contains(out.uvs[e], c)) {
            return Err(UvError::TrimOutOfBounds);
        }
    }
    Ok(())
}
