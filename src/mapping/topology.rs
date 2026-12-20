//! Weld geometry before filtering shared edges, then assign UV images at corners.
use super::{
    MAX_TRIANGLES, MAX_VERTICES, MapMode, MapOptions, MapResult, StripFallback, UnwrapMode,
};
pub(super) use crate::unwrapping::topology::next;
use crate::{
    check_cancel,
    error::{Result, UvError},
    unwrapping::topology::{
        Face, NONE, PLANAR_COS, Topology as Surface, canonical_f64_bits, edge_key, join_geometry,
        manifold_pairs, weld_positions,
    },
};
use glam::{DVec2, DVec3};
use std::sync::atomic::AtomicBool;

/// UV arrays are per vertex. Slots, selection and edge bits are per triangle.
/// Bit j marks the directed edge from j to (j + 1) % 3. Either side suffices.
#[derive(Clone, Copy, Default)]
pub struct MeshInput<'a> {
    pub positions: &'a [DVec3],
    pub indices: &'a [u32],
    pub input_uv: Option<&'a [DVec2]>,
    pub dest_uv: Option<&'a [DVec2]>,
    pub slots: Option<&'a [u32]>,
    pub selected: Option<&'a [u8]>,
    pub seam_mask: Option<&'a [u8]>,
    pub seam_edges: &'a [(u32, u32)],
}

#[derive(Clone, Copy, PartialEq)]
struct CutPolicy {
    index: bool,
    material: bool,
    source: bool,
    source_scale: DVec2,
    threshold: f64,
}
impl CutPolicy {
    fn new(c: &MapOptions) -> Self {
        let unwrap = c.mapping == MapMode::Unwrap
            || (c.mapping == MapMode::Strip && c.fallback == StripFallback::Unwrap);
        let artist = unwrap && c.mode == UnwrapMode::Seams;
        Self {
            index: c.keep_index_seams,
            material: c.split_materials,
            source: c.mapping == MapMode::Edit
                || artist
                || (c.use_input_uv_seams && c.mode != UnwrapMode::Manual),
            source_scale: if artist { c.size() } else { DVec2::ONE },
            threshold: if c.mapping == MapMode::Unwrap {
                threshold(c)
            } else {
                -2.
            },
        }
    }
}

pub(super) fn threshold(c: &MapOptions) -> f64 {
    match c.mode {
        UnwrapMode::Planar => PLANAR_COS,
        UnwrapMode::Auto => c.hard_angle_deg.to_radians().cos(),
        _ => -2.,
    }
}

/// Reusable selected surface. Only opposite, two-face edges can be crossed.
#[derive(Clone)]
pub struct Topology {
    pub(super) mesh: Surface,
    pub(super) geom: Vec<u32>,
    pub(super) applied_seams: usize,
    policy: CutPolicy,
    vertex_ids: Vec<u32>,
    seam_mask: Vec<u8>,
    // Original vertex index and destination, in unselected corner order.
    preserved: Vec<(u32, DVec2)>,
}

fn prev(e: usize) -> usize {
    next(next(e))
}
struct Union(Vec<u32>);
impl Union {
    fn new(n: usize) -> Self {
        Self((0..n as u32).collect())
    }
    fn root(&mut self, mut i: usize) -> usize {
        while self.0[i] as usize != i {
            self.0[i] = self.0[self.0[i] as usize];
            i = self.0[i] as usize;
        }
        i
    }
    fn join(&mut self, a: usize, b: usize) {
        let (x, y) = (self.root(a), self.root(b));
        self.0[x.max(y)] = x.min(y) as u32;
    }
    fn edge(&mut self, a: usize, b: usize) {
        self.join(a, next(b));
        self.join(next(a), b);
    }
    fn dense(mut self) -> (Vec<u32>, usize) {
        let mut n = 0;
        // Every parent is <= its child, so parents have already been numbered.
        for i in 0..self.0.len() {
            let p = self.0[i] as usize;
            if p == i {
                self.0[i] = n;
                n += 1
            } else {
                self.0[i] = self.0[p]
            }
        }
        (self.0, n as usize)
    }
}

impl MapResult {
    pub(super) fn rebase(&mut self, chart_base: i32, group_base: u32) {
        for id in &mut self.chart_ids {
            if *id >= 0 {
                *id += chart_base;
            }
        }
        for id in &mut self.stacked_charts {
            *id += chart_base;
        }
        for group in &mut self.groups {
            *group += group_base;
        }
    }
}

impl Topology {
    /// Validate buffers and construct adjacency once. Unselected faces cannot
    /// make a selected shared edge non-manifold.
    pub fn new(m: MeshInput<'_>, c: &MapOptions, token: &AtomicBool) -> Result<Self> {
        Self::build(m, c, None, token)
    }
    pub(crate) fn build(
        m: MeshInput<'_>,
        c: &MapOptions,
        pool: Option<&rayon::ThreadPool>,
        token: &AtomicBool,
    ) -> Result<Self> {
        check_cancel(token)?;
        c.validate()?;
        let policy = CutPolicy::new(c);
        let n = m.indices.len();
        let v = m.positions.len();
        let count = n / 3;
        if !(3..=MAX_TRIANGLES * 3).contains(&n)
            || !n.is_multiple_of(3)
            || !(3..=MAX_VERTICES).contains(&v)
            || m.indices.iter().any(|&i| i as usize >= v)
            || m.selected
                .is_some_and(|s| s.len() != count || s.iter().any(|&x| x > 1))
            || m.seam_mask
                .is_some_and(|s| s.len() != count || s.iter().any(|&x| x > 7))
            || m.slots.is_some_and(|s| s.len() != count)
            || m.seam_edges.len() > n
            || m.positions.iter().any(|p| !p.is_finite())
            || [m.input_uv, m.dest_uv]
                .into_iter()
                .flatten()
                .any(|s| s.len() != v || s.iter().any(|p| !p.is_finite()))
            || policy.source && m.input_uv.is_none()
            || m.selected.is_some_and(|s| s.contains(&0)) && m.dest_uv.is_none()
        {
            return Err(UvError::InvalidInput);
        }
        check_cancel(token)?;
        let weld = || {
            weld_positions(
                m.positions
                    .iter()
                    .map(|p| p.to_array().map(canonical_f64_bits)),
                pool,
            )
        };
        let build_faces = || -> Result<_> {
            let selected: Vec<_> = (0..count)
                .map(|i| m.selected.is_none_or(|s| s[i] != 0))
                .collect();
            let mut faces = Vec::with_capacity(count);
            let mut preserved = Vec::new();
            let mut input_uv = if policy.source {
                vec![DVec2::ZERO; n]
            } else {
                vec![]
            };
            for (i, ids) in m.indices.chunks_exact(3).enumerate() {
                if i % 4096 == 0 {
                    check_cancel(token)?;
                }
                if selected[i] {
                    let p = std::array::from_fn(|j| m.positions[ids[j] as usize]);
                    // All projections require the same finite, nondegenerate
                    // local frame as standalone unwrap, including singletons.
                    faces.push(Face::new(p)?);
                    if policy.source {
                        let uv = m.input_uv.ok_or(UvError::InvalidInput)?;
                        for (j, &id) in ids.iter().enumerate() {
                            let point = uv[id as usize] * policy.source_scale;
                            if !point.is_finite() {
                                return Err(UvError::InvalidInput);
                            }
                            input_uv[3 * i + j] = point;
                        }
                    }
                } else {
                    faces.push(Face {
                        adj: [NONE; 3],
                        ..Default::default()
                    });
                    let dest = m.dest_uv.ok_or(UvError::InvalidInput)?;
                    preserved.extend(ids.iter().map(|&id| (id, dest[id as usize])));
                }
            }
            Ok((selected, faces, input_uv, preserved))
        };
        let (data, vertex_ids) = join_geometry(n, pool, build_faces, weld);
        let (selected, mut faces, input_uv, preserved) = data?;
        check_cancel(token)?;
        let geom: Vec<_> = m
            .indices
            .iter()
            .map(|&id| vertex_ids[id as usize])
            .collect();
        let mut cuts = Vec::with_capacity(m.seam_edges.len());
        for &(a, b) in m.seam_edges {
            if a as usize >= v
                || b as usize >= v
                || vertex_ids[a as usize] == vertex_ids[b as usize]
            {
                return Err(UvError::InvalidInput);
            }
            cuts.push(edge_key(vertex_ids[a as usize], vertex_ids[b as usize]));
        }
        cuts.sort_unstable();
        let pairs = manifold_pairs(&geom, &selected, pool);
        let mut seam_mask = m
            .seam_mask
            .map_or_else(|| vec![0; count], ToOwned::to_owned);
        let mut applied_seams = 0;
        let split = |i: usize, j: usize| {
            policy.index && m.indices[i] != m.indices[j]
                || policy.source
                    && m.input_uv
                        .is_some_and(|s| s[m.indices[i] as usize] != s[m.indices[j] as usize])
        };
        for (i, &(a, b)) in pairs.iter().enumerate() {
            if i % 8192 == 0 {
                check_cancel(token)?
            }
            let explicit = seam_mask[a / 3] & (1 << (a % 3)) != 0
                || seam_mask[b / 3] & (1 << (b % 3)) != 0
                || cuts
                    .binary_search(&edge_key(geom[a], geom[next(a)]))
                    .is_ok();
            if explicit {
                applied_seams += 1;
                seam_mask[a / 3] |= 1 << (a % 3);
                seam_mask[b / 3] |= 1 << (b % 3);
            } else if !(split(a, next(b))
                || split(next(a), b)
                || policy.material && m.slots.is_some_and(|s| s[a / 3] != s[b / 3]))
                && faces[a / 3].normal.dot(faces[b / 3].normal) + 4. * f64::EPSILON
                    >= policy.threshold
            {
                faces[a / 3].adj[a % 3] = b as u32;
                faces[b / 3].adj[b % 3] = a as u32;
            }
        }
        let mesh = Surface {
            faces,
            pairs,
            selected,
            input_uv,
            images: 0,
        };
        let mut topo = Self {
            mesh,
            geom,
            applied_seams,
            policy,
            vertex_ids,
            seam_mask,
            preserved,
        };
        topo.build_images();
        check_cancel(token)?;
        Ok(topo)
    }

    pub(super) fn check_options(&self, c: &MapOptions) -> Result<()> {
        if self.policy != CutPolicy::new(c) {
            return Err(UvError::InvalidInput);
        }
        Ok(())
    }

    pub(super) fn active(&self, edge: Option<(u32, u32)>) -> Result<Option<(u32, u32)>> {
        edge.map(|(a, b)| {
            let id = |i: u32| {
                self.vertex_ids
                    .get(i as usize)
                    .copied()
                    .ok_or(UvError::InvalidActiveEdge)
            };
            Ok((id(a)?, id(b)?))
        })
        .transpose()
    }

    /// Corner image before chart partitioning. Unselected corners have no image.
    pub fn uv_vert_id(&self, corner: usize) -> Option<u32> {
        self.mesh
            .selected
            .get(corner / 3)
            .filter(|&&x| x)
            .map(|_| self.mesh.faces[corner / 3].uv_vert_id[corner % 3])
    }
    pub fn applied_seams(&self) -> usize {
        self.applied_seams
    }
    pub fn seam_mask(&self) -> &[u8] {
        &self.seam_mask
    }

    pub(super) fn links(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.mesh
            .faces
            .iter()
            .flat_map(|f| f.adj)
            .enumerate()
            .filter_map(|(i, b)| (b != NONE && i < b as usize).then_some((i, b as usize)))
    }
    pub(super) fn restrict(
        &mut self,
        keep: impl Fn(usize) -> bool,
        join: impl Fn(usize, usize) -> bool,
    ) {
        for (i, s) in self.mesh.selected.iter_mut().enumerate() {
            *s &= keep(i)
        }
        for (i, f) in self.mesh.faces.iter_mut().enumerate() {
            for (j, e) in f.adj.iter_mut().enumerate() {
                if *e != NONE
                    && (!self.mesh.selected[i]
                        || !self.mesh.selected[*e as usize / 3]
                        || !join(3 * i + j, *e as usize))
                {
                    *e = NONE
                }
            }
        }
        self.build_images();
    }
    fn union(&self) -> Union {
        let mut u = Union::new(self.geom.len());
        for (a, b) in self.links() {
            u.edge(a, b)
        }
        u
    }
    fn build_images(&mut self) {
        let mut u = self.union();
        // A lone slit ending inside a closed fan still has an alternate path
        // around its tip. Break that path before assigning any image IDs.
        if self.applied_seams != 0 {
            let mut changed = false;
            for &(a, b) in &self.mesh.pairs {
                if self.seam_mask[a / 3] & (1 << (a % 3)) == 0 {
                    continue;
                }
                for (x, y) in [(a, b), (b, a)] {
                    if u.root(x) == u.root(next(y)) {
                        let e = prev(x);
                        let other = self.mesh.faces[e / 3].adj[e % 3];
                        if other != NONE {
                            self.mesh.faces[e / 3].adj[e % 3] = NONE;
                            self.mesh.faces[other as usize / 3].adj[other as usize % 3] = NONE;
                            changed = true;
                        }
                    }
                }
            }
            if changed {
                u = self.union()
            }
        }
        let (ids, count) = u.dense();
        self.mesh.images = count;
        for (f, v) in self.mesh.faces.iter_mut().zip(ids.chunks_exact(3)) {
            f.uv_vert_id.copy_from_slice(v)
        }
    }

    pub(super) fn finish(
        &self,
        out: &mut MapResult,
        size: DVec2,
        token: &AtomicBool,
    ) -> Result<()> {
        let mut groups = Union::new(self.geom.len());
        let mut lengths = Vec::new();
        for (i, &(a, b)) in self.mesh.pairs.iter().enumerate() {
            if i % 8192 == 0 {
                check_cancel(token)?;
            }
            let face = &self.mesh.faces[a / 3];
            if face.adj[a % 3] != NONE && continuous(out, a, b) {
                groups.edge(a, b)
            } else {
                lengths.push(face.p[a % 3].distance(face.p[(a + 1) % 3]));
                if self.seam_mask[a / 3] & (1 << (a % 3)) == 0 {
                    out.additional_seams += 1;
                }
            }
        }
        lengths.sort_unstable_by(f64::total_cmp);
        out.seam_metres = lengths.into_iter().sum();
        if !out.seam_metres.is_finite() || !out.repaired_area.is_finite() {
            return Err(UvError::InvalidInput);
        }
        let mut first = if self.preserved.is_empty() {
            vec![]
        } else {
            vec![NONE; self.vertex_ids.len()]
        };
        let mut preserved = self.preserved.iter();
        for (e, p) in out.uvs.iter_mut().enumerate() {
            if e % 8192 == 0 {
                check_cancel(token)?;
            }
            if self.mesh.selected[e / 3] {
                if out.chart_ids[e / 3] < 0 || !p.is_finite() {
                    return Err(UvError::InvalidInput);
                }
                *p /= size;
            } else {
                let &(id, uv) = preserved.next().ok_or(UvError::InvalidInput)?;
                *p = uv;
                let prev = &mut first[id as usize];
                if *prev == NONE {
                    *prev = e as u32
                } else {
                    groups.join(e, *prev as usize)
                }
            }
        }
        out.groups = groups.dense().0;
        Ok(())
    }
}

pub(super) fn continuous(out: &MapResult, a: usize, b: usize) -> bool {
    out.chart_ids[a / 3] == out.chart_ids[b / 3]
        && out.uvs[a] == out.uvs[next(b)]
        && out.uvs[next(a)] == out.uvs[b]
}
