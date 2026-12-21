//! Triangle-corner parameterization. A vertex may have several images across a cut.
mod partition;
pub mod relax;
mod solver;
pub(crate) mod topology;
use crate::{
    MAX_TRIANGLES, check_cancel,
    error::{Result, UvError},
    types::{TriangleCorner, UnwrapMode},
    validation::UvTriangle,
    worker_pool,
};
use glam::DVec2;
use std::sync::atomic::AtomicBool;
use topology::{Face, Topology, next};

/// Source dimensions convert normalized artist coordinates to a Euclidean
/// space before fitting. Use 1 by 1 for already metric coordinates.
#[derive(Clone, Copy, Debug)]
pub struct UnwrapOptions {
    pub hard_angle_deg: f64,
    pub mode: UnwrapMode,
    pub workers: usize,
    pub source_width: f64,
    pub source_height: f64,
}
impl Default for UnwrapOptions {
    fn default() -> Self {
        Self {
            hard_angle_deg: 65.,
            mode: UnwrapMode::Auto,
            workers: 4,
            source_width: 1.,
            source_height: 1.,
        }
    }
}

/// Chart-local coordinates in original corner order and one dense chart ID per face.
#[derive(Debug, Default)]
pub struct UnwrapResult {
    pub uvs: Vec<DVec2>,
    pub chart_ids: Vec<i32>,
    pub chart_count: usize,
    pub repaired_triangles: usize,
    pub repaired_area: f64,
    pub seam_metres: f64,
}
impl UnwrapResult {
    fn empty(count: usize) -> Self {
        Self {
            uvs: vec![DVec2::ZERO; count * 3],
            chart_ids: vec![-1; count],
            ..Default::default()
        }
    }
}

// Generation counters avoid clearing a mesh-sized vertex map per patch.
#[derive(Default)]
struct Scratch {
    profile: SolverProfile,
    image: Vec<(u32, u32)>,
    allowed: Vec<u32>,
    generation: u32,
    pcg: solver::PcgBuffers,
    x: Vec<DVec2>,
    diag: Vec<f64>,
    rows: Vec<([usize; 3], [DVec2; 3], f64)>,
    tris: Vec<UvTriangle>,
}
impl Scratch {
    fn stamp(&mut self) -> u32 {
        self.generation += 1;
        self.generation
    }
    fn allow(&mut self, faces: &[Face], ids: impl Iterator<Item = usize>) -> u32 {
        let stamp = self.stamp();
        self.allowed.resize(faces.len(), 0);
        for i in ids {
            self.allowed[i] = stamp;
        }
        stamp
    }
}
/// Unwrap manifold neighbors, respecting tag boundaries. Interior seam
/// length includes cuts within a chart but excludes open mesh edges.
pub fn unwrap(
    input: &[TriangleCorner],
    options: &UnwrapOptions,
    token: &AtomicBool,
) -> Result<UnwrapResult> {
    check_cancel(token)?;
    if input.is_empty()
        || !input.len().is_multiple_of(3)
        || input.len() > MAX_TRIANGLES * 3
        || !(1..=16).contains(&options.workers)
        || !(0.0..=180.).contains(&options.hard_angle_deg)
        || ![options.source_width, options.source_height]
            .iter()
            .all(|&v| v.is_finite() && v > 0.)
    {
        return Err(UvError::InvalidInput);
    }
    let pool = if options.mode == UnwrapMode::Planar {
        None
    } else {
        worker_pool(options.workers.min(input.len() / 3))?
    };
    let topology = Topology::new(input, options, pool.as_ref(), token)?;
    let mut out = unwrap_with_pool(
        &topology,
        options.mode,
        pool.as_ref(),
        SolverProfile::Legacy,
        token,
    )?;
    let mut lengths = vec![];
    for &(a, b) in &topology.pairs {
        if out.chart_ids[a / 3] != out.chart_ids[b / 3]
            || out.uvs[a] != out.uvs[next(b)]
            || out.uvs[next(a)] != out.uvs[b]
        {
            lengths.push(input[a].position.distance(input[next(a)].position))
        }
    }
    lengths.sort_unstable_by(f64::total_cmp);
    out.seam_metres = lengths.into_iter().sum();
    check_cancel(token)?;
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SolverProfile {
    #[default]
    Legacy,
    Indexed,
}

pub(crate) fn unwrap_with_pool(
    topology: &Topology,
    mode: UnwrapMode,
    pool: Option<&rayon::ThreadPool>,
    profile: SolverProfile,
    token: &AtomicBool,
) -> Result<UnwrapResult> {
    let faces = &topology.faces;
    let out = if mode == UnwrapMode::Planar {
        topology::planar(topology, token)?
    } else {
        let workers = pool.map_or(1, rayon::ThreadPool::current_num_threads);
        let run = || partition::develop(topology, mode, profile, workers, token);
        let parts = if let Some(pool) = pool {
            pool.install(run)
        } else {
            run()
        }?;
        let mut out = UnwrapResult::empty(faces.len());
        out.chart_count = parts.len();
        for (id, (patch, depth)) in parts.into_iter().enumerate() {
            if patch.ids.len() == 1 {
                topology::check_singleton(patch.indices[0].map(|i| patch.uv[i]))?;
            }
            for (&face, indices) in patch.ids.iter().zip(&patch.indices) {
                out.chart_ids[face] = id as i32;
                if depth > 0 {
                    out.repaired_triangles += 1;
                    out.repaired_area += faces[face].area
                }
                for (k, &vertex) in indices.iter().enumerate() {
                    out.uvs[3 * face + k] = patch.uv[vertex]
                }
            }
        }
        out
    };
    check_cancel(token)?;
    Ok(out)
}
