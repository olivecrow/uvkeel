//! Chart-aware selection over indexed geometry with per-corner UVs.
//! An element's stable handle within a revision is its first flat corner.
//! Matching by coordinates never changes indices, charts or weld groups.
use crate::{
    MAX_TRIANGLES, check_cancel,
    error::{Result, UvError},
    mapping::MAX_VERTICES,
    unwrapping::topology::{canonical_f64_bits, next},
};
use glam::DVec3;
use smallvec::SmallVec;
use std::{
    collections::{HashMap, HashSet},
    sync::atomic::AtomicBool,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MatchBy {
    /// Same source position index or unordered pair of indices.
    Mesh,
    /// Exact XYZ, even across distinct position indices.
    #[default]
    Position3d,
    /// Exact UVs in the supplied coordinate space, including unrelated stacks.
    PositionUv,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Restrict the seeds only. Matches can belong to any chart.
    pub chart_id: Option<i32>,
    pub include_shared: bool,
    pub match_by: MatchBy,
}

/// Unexpanded mesh seeds must identify one UV image each in scope. For a
/// split use a chart ID or flat corner. Edges start there in face order.
#[derive(Debug)]
pub enum Seeds {
    Vertices(Vec<u32>),
    Edges(Vec<[u32; 2]>),
    VertexCorners(Vec<usize>),
    EdgeCorners(Vec<usize>),
}
impl Seeds {
    pub fn is_edge(&self) -> bool {
        matches!(self, Self::Edges(_) | Self::EdgeCorners(_))
    }
}

#[derive(Debug)]
pub struct Element {
    /// First occurrence of this UV vertex or directed face edge.
    pub corner: usize,
    /// An actual seed occurrence. All members of a match group share this ID.
    pub reference_corner: usize,
    pub seed: bool,
    /// Whether the source indices match those of the reference, in either order.
    pub same_mesh: bool,
    /// Edge direction relative to the reference in the requested match space.
    /// None for vertices or when the two endpoint keys are equal.
    pub reversed: Option<bool>,
    /// Every face occurrence of the same UV element, in corner order.
    pub incidents: SmallVec<[usize; 2]>,
}

#[derive(Debug)]
pub struct Selection {
    pub elements: Vec<Element>,
    /// All occurrences of the selected vertices or edge endpoints.
    pub corners: Vec<usize>,
    pub vertex_count: usize,
}

/// The position index, chart, optional weld group and UV distinguish a UV
/// vertex. Multiple face corners at one such vertex identify a single element.
pub struct Index<'a> {
    positions: &'a [DVec3],
    indices: &'a [u32],
    chart_ids: &'a [i32],
    uv: &'a [[f64; 2]],
    vertex: Vec<u32>,
}

fn ordered<T: Ord>(mut pair: [T; 2]) -> [T; 2] {
    if pair[1] < pair[0] {
        pair.swap(0, 1)
    }
    pair
}

type Identity = [u32; 2];
type MatchKey = [[u64; 3]; 2];

impl<'a> Index<'a> {
    pub fn new(
        positions: &'a [DVec3],
        indices: &'a [u32],
        chart_ids: &'a [i32],
        uv: &'a [[f64; 2]],
        weld_groups: Option<&[u32]>,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        check_cancel(cancel)?;
        if positions.len() > MAX_VERTICES
            || !(1..=MAX_TRIANGLES).contains(&chart_ids.len())
            || indices.len() != 3 * chart_ids.len()
            || uv.len() != indices.len()
            || weld_groups.is_some_and(|v| v.len() != indices.len())
            || chart_ids.iter().any(|&id| id < 0)
            || positions.iter().any(|p| !p.is_finite())
        {
            return Err(UvError::InvalidInput);
        }
        let mut first = HashMap::new();
        let mut vertex = Vec::with_capacity(indices.len());
        for (c, &v) in indices.iter().enumerate() {
            if c % 8192 == 0 {
                check_cancel(cancel)?;
            }
            if v as usize >= positions.len() || !uv[c].iter().all(|x| x.is_finite()) {
                return Err(UvError::InvalidInput);
            }
            let key = (
                chart_ids[c / 3],
                v,
                weld_groups.map_or(0, |g| g[c]),
                uv[c].map(canonical_f64_bits),
            );
            vertex.push(*first.entry(key).or_insert(c as u32));
        }
        Ok(Self {
            positions,
            indices,
            chart_ids,
            uv,
            vertex,
        })
    }

    /// Canonical flat corner of the UV vertex at this occurrence.
    pub fn vertex_corner(&self, c: usize) -> Option<usize> {
        self.vertex.get(c).map(|&v| v as usize)
    }

    /// Look up seeds and all corresponding elements without editing the mesh.
    pub fn shared(
        &self,
        seeds: &Seeds,
        match_by: MatchBy,
        chart_id: Option<i32>,
        cancel: &AtomicBool,
    ) -> Result<Selection> {
        self.select(
            seeds,
            Options {
                chart_id,
                include_shared: true,
                match_by,
            },
            cancel,
        )
    }

    fn key(&self, c: usize, edge: bool, by: MatchBy) -> MatchKey {
        let point = |i: usize| match by {
            MatchBy::Mesh => [self.indices[i] as u64, 0, 0],
            MatchBy::Position3d => self.positions[self.indices[i] as usize]
                .to_array()
                .map(canonical_f64_bits),
            MatchBy::PositionUv => {
                let [u, v] = self.uv[i].map(canonical_f64_bits);
                [u, v, 0]
            }
        };
        let a = point(c);
        [a, if edge { point(next(c)) } else { a }]
    }

    /// Resolve the seeds once, then match both endpoints against that fixed set.
    /// Reversed edges and repeated face occurrences never multiply results.
    pub fn select(
        &self,
        seeds: &Seeds,
        options: Options,
        cancel: &AtomicBool,
    ) -> Result<Selection> {
        check_cancel(cancel)?;
        let edge = seeds.is_edge();
        let pair = |ids: &[u32], c: usize| ordered([ids[c], ids[if edge { next(c) } else { c }]]);
        let in_scope = |c: usize| {
            options
                .chart_id
                .is_none_or(|id| self.chart_ids[c / 3] == id)
        };
        let mut requested = HashSet::<Identity>::new();
        let mut groups = HashMap::<MatchKey, usize>::new();
        let mut add = |c: usize| {
            requested.insert(pair(&self.vertex, c));
            groups
                .entry(ordered(self.key(c, edge, options.match_by)))
                .or_insert(c);
        };
        let mut wanted = HashMap::new();
        match seeds {
            Seeds::VertexCorners(v) | Seeds::EdgeCorners(v) => {
                for &c in v {
                    if c >= self.vertex.len() || !in_scope(c) {
                        return Err(UvError::InvalidInput);
                    }
                    add(c);
                }
            }
            Seeds::Vertices(ids) => wanted.extend(ids.iter().map(|&v| ([v, v], false))),
            Seeds::Edges(pairs) => wanted.extend(pairs.iter().map(|&p| (ordered(p), false))),
        }
        if !wanted.is_empty() {
            for c in 0..self.vertex.len() {
                if c % 8192 == 0 {
                    check_cancel(cancel)?;
                }
                if in_scope(c)
                    && let Some(found) = wanted.get_mut(&pair(self.indices, c))
                {
                    *found = true;
                    add(c);
                }
            }
            if wanted.values().any(|&found| !found)
                || (!options.include_shared && requested.len() != wanted.len())
            {
                return Err(UvError::InvalidInput);
            }
        }
        drop(wanted);
        if requested.is_empty() {
            return Err(UvError::InvalidInput);
        }

        let mut elements = Vec::<Element>::new();
        let mut seen = HashMap::new();
        let mut selected = vec![false; self.vertex.len()];
        for c in 0..self.vertex.len() {
            if c % 8192 == 0 {
                check_cancel(cancel)?;
            }
            let id = pair(&self.vertex, c);
            let seed = requested.contains(&id);
            if !options.include_shared && !seed {
                continue;
            }
            let key = self.key(c, edge, options.match_by);
            let Some(&reference) = groups.get(&ordered(key)) else {
                continue;
            };
            let i = *seen.entry(id).or_insert_with(|| {
                let reference_key = self.key(reference, edge, options.match_by);
                elements.push(Element {
                    corner: c,
                    reference_corner: reference,
                    seed,
                    same_mesh: pair(self.indices, c) == pair(self.indices, reference),
                    reversed: (edge && key[0] != key[1]).then_some(key != reference_key),
                    incidents: SmallVec::new(),
                });
                for v in id {
                    selected[v as usize] = true;
                }
                elements.len() - 1
            });
            elements[i].incidents.push(c);
        }
        let vertex_count = selected.iter().filter(|&&v| v).count();
        let corners = self
            .vertex
            .iter()
            .enumerate()
            .filter_map(|(i, &v)| selected[v as usize].then_some(i))
            .collect();
        Ok(Selection {
            elements,
            vertex_count,
            corners,
        })
    }
}
