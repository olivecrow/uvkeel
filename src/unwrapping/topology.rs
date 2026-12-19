//! Directed half-edges use corner indices. Only opposite two-face edges are traversable.
use super::{Scratch, UnwrapOptions, UnwrapResult};
use crate::{
    check_cancel,
    error::{Result, UvError},
    types::{TriangleCorner, UnwrapMode},
};
use glam::{DVec2, DVec3};
use rayon::{ThreadPool, prelude::*};
use std::sync::atomic::AtomicBool;

pub(crate) const NONE: u32 = u32::MAX;
#[derive(Clone, Default)]
pub struct Face {
    pub p: [DVec3; 3],
    pub normal: DVec3,
    pub area: f64,
    pub adj: [u32; 3],
    pub uv_vert_id: [u32; 3],
    pub(crate) len: f64,
    pub(crate) inv_len: f64,
    pub(crate) local: DVec2,
}
impl Face {
    pub(crate) fn new(p: [DVec3; 3]) -> Result<Self> {
        let edge = p[1] - p[0];
        let second = p[2] - p[0];
        let normal = edge.cross(second);
        let area = normal.length() * 0.5;
        if area <= 1e-13 || !area.is_finite() {
            return Err(UvError::DegenerateGeometry);
        }
        let squared = edge.length_squared();
        let len = squared.sqrt();
        let inv_len = len.recip();
        if !squared.is_finite() || !len.is_finite() || len <= 0. || !inv_len.is_finite() {
            return Err(UvError::DegenerateGeometry);
        }
        let local = DVec2::new(edge.dot(second), 2. * area) * (len / squared);
        if !local.is_finite() || local.y <= 0. {
            return Err(UvError::DegenerateGeometry);
        }
        Ok(Self {
            p,
            normal: normal.normalize(),
            area,
            adj: [NONE; 3],
            uv_vert_id: [0; 3],
            len,
            inv_len,
            local,
        })
    }
    pub fn neighbor(&self, j: usize) -> Option<(usize, usize)> {
        let e = self.adj[j];
        if e == NONE {
            None
        } else {
            Some((e as usize / 3, e as usize % 3))
        }
    }
}
pub(crate) fn next(e: usize) -> usize {
    if e % 3 == 2 { e - 2 } else { e + 1 }
}
pub(crate) fn edge_key(a: u32, b: u32) -> u64 {
    ((a.min(b) as u64) << 32) | a.max(b) as u64
}
pub(crate) fn canonical_f64_bits(x: f64) -> u64 {
    if x == 0. { 0 } else { x.to_bits() }
}
// Face geometry and geometric vertex IDs are independent until adjacency.
pub(crate) fn join_geometry<A: Send, B: Send>(
    corners: usize,
    pool: Option<&ThreadPool>,
    faces: impl FnOnce() -> A + Send,
    weld: impl FnOnce() -> B + Send,
) -> (A, B) {
    if corners >= 32768
        && let Some(pool) = pool
    {
        pool.install(|| rayon::join(faces, weld))
    } else {
        (faces(), weld())
    }
}

// Sorting dominates the fixed cost on meshes with many small charts.
// Always use the caller's pool, including for the two topology sorts.
fn sort_keys<K: Ord + Send>(items: &mut [(K, u32)], pool: Option<&ThreadPool>) {
    if items.len() >= 32768
        && let Some(pool) = pool
    {
        pool.install(|| items.par_sort_unstable_by(|a, b| a.0.cmp(&b.0)))
    } else {
        items.sort_unstable_by(|a, b| a.0.cmp(&b.0))
    }
}
pub(crate) fn weld_positions<K: Ord + Send>(
    keys: impl ExactSizeIterator<Item = K>,
    pool: Option<&ThreadPool>,
) -> Vec<u32> {
    let mut ids = vec![0; keys.len()];
    let mut items: Vec<_> = keys.enumerate().map(|(i, k)| (k, i as u32)).collect();
    sort_keys(&mut items, pool);
    let mut id = 0;
    for (i, (k, j)) in items.iter().enumerate() {
        if i > 0 && items[i - 1].0 != *k {
            id += 1
        }
        ids[*j as usize] = id;
    }
    ids
}
pub(crate) fn manifold_pairs(
    v: &[u32],
    selected: &[bool],
    pool: Option<&ThreadPool>,
) -> Vec<(usize, usize)> {
    let mut edges = Vec::with_capacity(v.len());
    edges.extend(
        (0..v.len())
            .filter(|&e| selected[e / 3])
            .map(|e| (edge_key(v[e], v[next(e)]), e as u32)),
    );
    sort_keys(&mut edges, pool);
    let mut pairs = Vec::with_capacity(v.len() / 2);
    for run in edges.chunk_by(|a, b| a.0 == b.0) {
        if let &[(_, a), (_, b)] = run {
            let (a, b) = (a as usize, b as usize);
            if a / 3 != b / 3 && v[a] == v[next(b)] && v[b] == v[next(a)] {
                pairs.push((a, b))
            }
        }
    }
    pairs
}

#[derive(Clone)]
pub(crate) struct Topology {
    pub selected: Vec<bool>,
    pub faces: Vec<Face>,
    pub pairs: Vec<(usize, usize)>,
    pub input_uv: Vec<DVec2>,
    pub images: usize,
}
impl Topology {
    pub fn new(
        input: &[TriangleCorner],
        options: &UnwrapOptions,
        pool: Option<&ThreadPool>,
        token: &AtomicBool,
    ) -> Result<Self> {
        let seams = options.mode == UnwrapMode::Seams;
        let scale = DVec2::new(options.source_width, options.source_height);
        let build_faces = || -> Result<_> {
            let mut input_uv = Vec::new();
            let mut faces = Vec::with_capacity(input.len() / 3);
            for (i, corners) in input.chunks_exact(3).enumerate() {
                if i % 4096 == 0 {
                    check_cancel(token)?
                }
                let p = std::array::from_fn(|j| corners[j].position);
                if !p.iter().all(|v| v.is_finite()) {
                    return Err(UvError::InvalidInput);
                }
                if seams {
                    for corner in corners {
                        let uv = corner.uv * scale;
                        if !uv.is_finite() {
                            return Err(UvError::InvalidInput);
                        }
                        input_uv.push(uv);
                    }
                }
                faces.push(Face::new(p)?);
            }
            Ok((faces, input_uv))
        };
        let weld = || {
            weld_positions(
                input
                    .iter()
                    .map(|c| c.position.to_array().map(canonical_f64_bits)),
                pool,
            )
        };
        let (data, mut ids) = join_geometry(input.len(), pool, build_faces, weld);
        let (mut faces, input_uv) = data?;
        check_cancel(token)?;
        let selected = vec![true; faces.len()];
        let pairs = manifold_pairs(&ids, &selected, pool);
        // Establish geometric manifoldness before applying tags, so a cut on
        // the third face of a non-manifold edge cannot create a false pair.
        if seams
            || input
                .iter()
                .any(|c| c.index != input[0].index || c.slot != input[0].slot)
        {
            ids = weld_positions(
                input.iter().enumerate().map(|(i, c)| {
                    (
                        ids[i],
                        c.index,
                        c.slot,
                        if seams {
                            c.uv.to_array().map(canonical_f64_bits)
                        } else {
                            [0; 2]
                        },
                    )
                }),
                pool,
            );
        }
        let threshold = match options.mode {
            UnwrapMode::Auto => options.hard_angle_deg.to_radians().cos(),
            UnwrapMode::Seams | UnwrapMode::Manual => -1.,
            UnwrapMode::Planar => PLANAR_COS,
        };
        for &(a, b) in &pairs {
            if ids[a] == ids[next(b)]
                && ids[next(a)] == ids[b]
                && faces[a / 3].normal.dot(faces[b / 3].normal) + 4. * f64::EPSILON >= threshold
            {
                faces[a / 3].adj[a % 3] = b as u32;
                faces[b / 3].adj[b % 3] = a as u32;
            }
        }
        let images = ids.iter().max().copied().unwrap_or(0) as usize + 1;
        for (face, v) in faces.iter_mut().zip(ids.chunks_exact(3)) {
            face.uv_vert_id.copy_from_slice(v)
        }
        check_cancel(token)?;
        Ok(Self {
            selected,
            faces,
            pairs,
            input_uv,
            images,
        })
    }
}

pub(crate) const PLANAR_COS: f64 = 1. - 1e-10;

// Singleton patches skip the solver's Float32 acceptance test.
pub(super) fn check_singleton(points: [DVec2; 3]) -> Result<()> {
    for [a, b, c] in [points, points.map(|p| p.as_vec2().as_dvec2())] {
        let twice = (b - a).perp_dot(c - a);
        if !twice.is_finite() || crate::validation::collapsed([a, b, c], twice) {
            return Err(UvError::DegenerateGeometry);
        }
    }
    Ok(())
}

/// Anchor each component to the seed plane so small changes in normal
/// cannot accumulate along a curved surface.
pub(super) fn planar(topology: &Topology, token: &AtomicBool) -> Result<UnwrapResult> {
    let faces = &topology.faces;
    let mut out = UnwrapResult::empty(faces.len());
    let mut queue = Vec::new();
    for (seed, plane) in faces.iter().enumerate() {
        if !topology.selected[seed] || out.chart_ids[seed] >= 0 {
            continue;
        }
        let origin = plane.p[0];
        let u = (plane.p[1] - origin).normalize();
        let v = plane.normal.cross(u);
        let id = out.chart_count as i32;
        out.chart_count += 1;
        out.chart_ids[seed] = id;
        queue.clear();
        queue.push(seed);
        while let Some(i) = queue.pop() {
            check_cancel(token)?;
            let face = &faces[i];
            for k in 0..3 {
                let delta = face.p[k] - origin;
                out.uvs[3 * i + k] = DVec2::new(delta.dot(u), delta.dot(v));
                if let Some((other, _)) = face.neighbor(k)
                    && out.chart_ids[other] < 0
                    && plane.normal.dot(faces[other].normal) >= PLANAR_COS
                {
                    out.chart_ids[other] = id;
                    queue.push(other);
                }
            }
            if i == seed && queue.is_empty() {
                check_singleton(std::array::from_fn(|j| out.uvs[3 * i + j]))?;
            }
        }
    }
    Ok(out)
}

// Develop each shared edge isometrically. For cylinders and planar patches this
// is exact, including irregular triangulation and a cut where two fronts meet.
fn unfold_third_vertex(face: &Face, j: usize, a: DVec2, b: DVec2) -> DVec2 {
    let d = face.p[(j + 1) % 3] - face.p[j];
    let opposite = face.p[(j + 2) % 3] - face.p[j];
    let u = (b - a) / d.length_squared();
    a + u * d.dot(opposite) + u.perp() * (2. * face.area)
}
pub(super) fn stretch(face: &Face, x: [DVec2; 3]) -> f64 {
    let u = x[1] - x[0];
    let v = x[2] - x[0];
    let det = u.perp_dot(v) / (2. * face.area);
    if det <= 1e-16 {
        return f64::INFINITY;
    }
    let s = u * face.inv_len;
    let t = (v - s * face.local.x) / face.local.y;
    let h = (s.length_squared() + t.length_squared()) / (2. * det);
    h + (h * h - 1.).max(0.).sqrt()
}
pub(super) struct Patch {
    pub ids: Vec<usize>,
    pub indices: Vec<[usize; 3]>,
    pub uv: Vec<DVec2>,
    pub duplicates: bool,
}
pub(super) fn grow_patch(
    faces: &[Face],
    seed: usize,
    work: &mut Scratch,
    stamp: u32,
    initial: bool,
    seams: bool,
) -> Patch {
    let face = &faces[seed];
    // A singleton has no solver pass. Use the validated local frame directly.
    let mut uv = vec![DVec2::ZERO, DVec2::X * face.len, face.local];
    let mut ids = vec![seed];
    let mut indices = vec![[0, 1, 2]];
    work.allowed[seed] = 0;
    let generation = work.stamp();
    let image = &mut work.image;
    for (j, vertex) in face.uv_vert_id.into_iter().enumerate() {
        image[vertex as usize] = (j as u32, generation)
    }
    let mut duplicates = false;
    let mut cursor = 0;
    while cursor < ids.len() {
        let i = ids[cursor];
        let current = indices[cursor];
        cursor += 1;
        for j in 0..3 {
            let Some((n, k)) = faces[i].neighbor(j) else {
                continue;
            };

            let neighbor = &faces[n];
            if initial
                && !seams
                && face.normal.dot(neighbor.normal) < 0.32
                && ids.len() > 2
                && neighbor.normal.dot(faces[i].normal) < 0.97
            {
                continue;
            }
            if work.allowed[n] != stamp {
                continue;
            }
            work.allowed[n] = 0;
            let a = current[(j + 1) % 3];
            let b = current[j];
            let unfolded = unfold_third_vertex(neighbor, k, uv[a], uv[b]);
            let vertex = neighbor.uv_vert_id[(k + 2) % 3] as usize;
            let mut corners = [0; 3];
            corners[k] = a;
            corners[(k + 1) % 3] = b;
            let mut c = uv.len();
            let (existing, tag) = image[vertex];
            if tag == generation {
                let existing = existing as usize;
                corners[(k + 2) % 3] = existing;
                if stretch(neighbor, corners.map(|v| uv[v])) < if seams { 4. } else { 1.30 } {
                    c = existing
                }
            }
            if c == uv.len() {
                duplicates |= tag == generation;
                uv.push(unfolded);
                image[vertex] = (c as u32, generation);
            }
            corners[(k + 2) % 3] = c;
            ids.push(n);
            indices.push(corners);
        }
    }
    Patch {
        ids,
        indices,
        uv,
        duplicates,
    }
}
pub(super) fn weld_patch(
    patch: &Patch,
    faces: &[Face],
    artist: Option<&[DVec2]>,
    work: &mut Scratch,
) -> Patch {
    let generation = work.stamp();
    let map = &mut work.image;
    let mut uv = Vec::with_capacity(patch.uv.len());
    let mut indices = Vec::with_capacity(patch.indices.len());
    for (&i, corners) in patch.ids.iter().zip(&patch.indices) {
        indices.push(std::array::from_fn(|j| {
            let entry = &mut map[faces[i].uv_vert_id[j] as usize];
            if entry.1 != generation {
                *entry = (uv.len() as u32, generation);
                uv.push(artist.map_or(patch.uv[corners[j]], |input| input[3 * i + j]));
            }
            entry.0 as usize
        }));
    }
    Patch {
        ids: patch.ids.clone(),
        duplicates: false,
        indices,
        uv,
    }
}
