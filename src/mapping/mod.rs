//! Indexed UV mapping without atlas packing. Positions are in metres. Projection,
//! editing and audit use pixels, with normalized UVs at both public boundaries.
mod edit;
mod saved;
pub use saved::{Anchor, ChartEdit, Placement, align_charts, place_charts};
mod project;
mod strip;
mod topology;

pub use crate::{MAX_TRIANGLES, types::UnwrapMode};
use crate::{
    check_cancel,
    error::{Result, UvError},
    unwrapping,
    validation::{UvTriangle, ValidationOptions, validate},
    worker_pool,
};
use glam::{DVec2, DVec3};
use rayon::{ThreadPool, prelude::*};
use std::{sync::atomic::AtomicBool, time::Instant};
pub use topology::{MeshInput, Topology};

pub const MAX_VERTICES: usize = 3_000_000;
pub const MAX_MESHES: usize = 128;

macro_rules! choices {
    ($name:ident, $($item:ident = $value:literal),+) => {
        #[derive(Clone,Copy,Debug,PartialEq,Eq)]
        #[repr(u32)]
        pub enum $name { $($item=$value),+ }
        impl TryFrom<u32> for $name {
            type Error = UvError;
            fn try_from(v:u32) -> Result<Self> {
                match v { $($value => Ok(Self::$item),)+ _ => Err(UvError::InvalidInput) }
            }
        }
    }
}
choices!(
    MapMode,
    Unwrap = 0,
    Plane = 1,
    Faces = 2,
    Box = 3,
    Cylindrical = 4,
    Spherical = 5,
    Strip = 6,
    Edit = 7
);
choices!(StripFallback, Reject = 0, Unwrap = 1, Faces = 2);
choices!(
    Align,
    None = 0,
    WorldUp = 1,
    LongestEdge = 2,
    Rectify = 3,
    Bounds = 4
);
choices!(TrimAxis, U = 0, V = 1);
choices!(TrimFit, TileU = 0, TileV = 1, Fit = 2, Stretch = 3);
choices!(Stack, None = 0, Identical = 1, Mirrored = 2);

/// Shared settings for the initial mapping and optional chart edits.
#[derive(Clone, Debug)]
pub struct MapOptions {
    pub mapping: MapMode,
    pub mode: UnwrapMode,
    pub workers: usize,
    pub hard_angle_deg: f64,
    pub keep_index_seams: bool,
    pub split_materials: bool,
    pub use_input_uv_seams: bool,
    pub pixels_per_metre: f64,
    pub width_px: u32,
    pub height_px: u32,
    pub tile_origin: DVec3,
    pub u_axis: DVec3,
    pub v_axis: DVec3,
    pub axis: DVec3,
    pub seam_direction: DVec3,
    pub radius: f64,
    pub circumference_repeats: f64,
    pub active_edge: Option<(u32, u32)>,
    pub fallback: StripFallback,
    pub align_world_up: bool,
    pub align: Align,
    pub normalize_density: bool,
    pub scale: DVec2,
    pub flip_u: bool,
    pub flip_v: bool,
    pub rotate_deg: f64,
    pub trim_rect: Option<[f64; 4]>,
    pub trim_axis: TrimAxis,
    pub trim_fit: TrimFit,
    pub trim_inset_px: f64,
    pub stack: Stack,
    pub offset_px: DVec2,
    pub offset_uv: DVec2,
}
impl Default for MapOptions {
    fn default() -> Self {
        Self {
            mapping: MapMode::Unwrap,
            mode: UnwrapMode::Auto,
            workers: 4,
            hard_angle_deg: 65.,
            keep_index_seams: false,
            split_materials: false,
            use_input_uv_seams: false,
            pixels_per_metre: 256.,
            width_px: 2048,
            height_px: 2048,
            tile_origin: DVec3::ZERO,
            u_axis: DVec3::X,
            v_axis: DVec3::Y,
            axis: DVec3::Y,
            seam_direction: -DVec3::X,
            radius: 0.,
            circumference_repeats: 0.,
            active_edge: None,
            fallback: StripFallback::Reject,
            align_world_up: false,
            align: Align::None,
            normalize_density: false,
            scale: DVec2::ONE,
            flip_u: false,
            flip_v: false,
            rotate_deg: 0.,
            trim_rect: None,
            trim_axis: TrimAxis::U,
            trim_fit: TrimFit::Fit,
            trim_inset_px: 0.,
            stack: Stack::None,
            offset_px: DVec2::ZERO,
            offset_uv: DVec2::ZERO,
        }
    }
}
impl MapOptions {
    pub fn size(&self) -> DVec2 {
        DVec2::new(self.width_px as f64, self.height_px as f64)
    }
    pub(crate) fn validate(&self) -> Result<()> {
        if !(1..=16).contains(&self.workers)
            || self.width_px == 0
            || self.height_px == 0
            || !(0.0..=180.).contains(&self.hard_angle_deg)
            || self.pixels_per_metre <= 0.
            || self.scale.min_element() <= 0.
            || !self.scale.is_finite()
            || !self.tile_origin.is_finite()
            || !self.offset_px.is_finite()
            || !self.offset_uv.is_finite()
            || ![
                self.pixels_per_metre,
                self.rotate_deg,
                self.radius,
                self.circumference_repeats,
                self.trim_inset_px,
            ]
            .into_iter()
            .all(f64::is_finite)
            || ![self.u_axis, self.v_axis, self.axis, self.seam_direction]
                .into_iter()
                .all(DVec3::is_finite)
        {
            return Err(UvError::InvalidInput);
        }
        if self.active_edge.is_some()
            && self.mapping != MapMode::Strip
            && self.align != Align::Rectify
        {
            return Err(UvError::InvalidActiveEdge);
        }
        if self.trim_inset_px < 0. {
            return Err(UvError::TrimOutOfBounds);
        }
        if let Some(rect) = self.trim_rect {
            edit::Band::new(self, rect)?;
        }
        Ok(())
    }
}

/// Per-corner normalized output and weld groups, per-face chart IDs and diagnostics.
/// Group IDs distinguish separate images even when their coordinates coincide.
#[derive(Debug, Default)]
pub struct MapResult {
    pub uvs: Vec<DVec2>,
    pub chart_ids: Vec<i32>,
    pub groups: Vec<u32>,
    pub charts: usize,
    pub applied_seams: usize,
    pub additional_seams: usize,
    pub repaired_triangles: usize,
    pub repaired_area: f64,
    pub seam_metres: f64,
    pub recovered_quads: usize,
    pub strip_count: usize,
    pub fallback_triangles: usize,
    pub self_overlaps: usize,
    pub intentional_stacks: usize,
    /// IDs matched to a representative by the stack matcher, never inferred from overlap.
    pub stacked_charts: Vec<i32>,
    pub topology_ms: f64,
    pub mapping_ms: f64,
    pub edit_ms: f64,
    pub audit_ms: f64,
    pub elapsed_ms: f64,
}

impl MapResult {
    fn empty(count: usize) -> Self {
        Self {
            uvs: vec![DVec2::ZERO; 3 * count],
            chart_ids: vec![-1; count],
            ..Self::default()
        }
    }
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.
}

/// Map selected faces and preserve each unselected corner's destination UV.
pub fn map(input: MeshInput<'_>, options: &MapOptions, token: &AtomicBool) -> Result<MapResult> {
    let start = Instant::now();
    let mut out = map_batch(&[input], options, token)?.remove(0);
    out.elapsed_ms = ms(start);
    Ok(out)
}

/// Map independent surfaces in input order, sharing stack representatives and
/// a worker pool. The active edge uses concatenated vertex indices. Returned
/// chart and corner group IDs are batch-wide, with -1 for unselected faces.
pub fn map_batch(
    inputs: &[MeshInput<'_>],
    options: &MapOptions,
    token: &AtomicBool,
) -> Result<Vec<MapResult>> {
    check_cancel(token)?;
    options.validate()?;
    if !(1..=MAX_MESHES).contains(&inputs.len()) {
        return Err(UvError::InvalidInput);
    }
    let (mut vertices, mut corners) = (0, 0);
    for m in inputs {
        vertices += m.positions.len();
        corners += m.indices.len();
        if vertices > MAX_VERTICES || corners > 3 * MAX_TRIANGLES || m.indices.len() < 3 {
            return Err(UvError::InvalidInput);
        }
    }
    if let Some((a, b)) = options.active_edge
        && (a == b || a as usize >= vertices || b as usize >= vertices)
    {
        return Err(UvError::InvalidActiveEdge);
    }
    let pool = worker_pool(options.workers.min(corners / 3))?;
    let mut stacks = edit::StackIndex::default();
    let mut results = Vec::with_capacity(inputs.len());
    let mut local = options.clone();
    let mut base = 0;
    for &input in inputs {
        let range = base..base + input.positions.len() as u32;
        local.active_edge = match options.active_edge {
            Some((a, b)) if range.contains(&a) != range.contains(&b) => {
                return Err(UvError::InvalidActiveEdge);
            }
            Some((a, b)) if range.contains(&a) => Some((a - base, b - base)),
            _ => None,
        };
        base = range.end;
        let start = Instant::now();
        let topology = Topology::build(input, &local, pool.as_ref(), token)?;
        let topology_ms = ms(start);
        let mut out = map_with_pool(&topology, &local, pool.as_ref(), &mut stacks, token)?;
        out.topology_ms = topology_ms;
        out.elapsed_ms = ms(start);
        results.push(out);
    }
    // Each preceding result already has global, dense group IDs.
    let mut chart_base = 0;
    for i in 1..results.len() {
        check_cancel(token)?;
        let previous = &results[i - 1];
        chart_base += previous.charts as i32;
        let group_base = previous.groups.iter().max().copied().unwrap_or(0) + 1;
        results[i].rebase(chart_base, group_base);
    }
    check_cancel(token)?;
    Ok(results)
}

/// Reuse a mesh with the same cut policy. Projection, pixel-space edits and
/// worker count can change without repeating the position weld or edge sort.
pub fn map_topology(t: &Topology, c: &MapOptions, token: &AtomicBool) -> Result<MapResult> {
    let start = Instant::now();
    check_cancel(token)?;
    c.validate()?;
    t.check_options(c)?;
    let pool = worker_pool(c.workers.min(t.mesh.faces.len()))?;
    let mut out = map_with_pool(t, c, pool.as_ref(), &mut edit::StackIndex::default(), token)?;
    out.elapsed_ms = ms(start);
    Ok(out)
}

fn map_with_pool(
    t: &Topology,
    c: &MapOptions,
    pool: Option<&ThreadPool>,
    stacks: &mut edit::StackIndex,
    token: &AtomicBool,
) -> Result<MapResult> {
    let start = Instant::now();
    check_cancel(token)?;
    let mut out = match c.mapping {
        MapMode::Unwrap => unwrap_pixels(t, c, pool, token)?,
        MapMode::Strip => strip::straighten(t, c, pool, token)?,
        _ => project::project(t, c, pool, token)?,
    };
    out.mapping_ms = ms(start);
    out.applied_seams = t.applied_seams;
    check_cancel(token)?;
    let start = Instant::now();
    if c.align == Align::Rectify {
        strip::rectify(t, c, &mut out, token)?
    }
    let charts = edit::charts(&out.chart_ids);
    out.charts = charts.len();
    let surface = edit::Surface {
        topology: Some(t),
        boundary: None,
    };
    edit::apply(surface, c, &charts, &mut out, stacks, token)?;
    out.edit_ms = ms(start);
    check_cancel(token)?;
    let start = Instant::now();
    out.self_overlaps = audit(&charts, &out.uvs, c.size(), pool, token)?;
    t.finish(&mut out, c.size(), token)?;
    out.audit_ms = ms(start);
    check_cancel(token)?;
    Ok(out)
}

fn audit(
    charts: &[Vec<usize>],
    uvs: &[DVec2],
    size: DVec2,
    pool: Option<&ThreadPool>,
    token: &AtomicBool,
) -> Result<usize> {
    let inspect = |chart: &Vec<usize>| -> Result<usize> {
        check_cancel(token)?;
        let triangles: smallvec::SmallVec<[UvTriangle; 1]> = chart
            .iter()
            .map(|&i| UvTriangle {
                // Match the packer's normalized Float32 export. Keep the
                // original doubles for output and topology continuity.
                points: std::array::from_fn(|j| {
                    (uvs[3 * i + j] / size).as_vec2().as_dvec2() * size
                }),
                chart_id: 0,
            })
            .collect();
        let options = ValidationOptions {
            self_only: true,
            check_bounds: false,
            max_examples: 0,
            ..Default::default()
        };
        Ok(usize::from(
            !validate(&triangles, &options, None, token)?.is_valid(),
        ))
    };
    if let Some(pool) = pool {
        pool.install(|| charts.par_iter().map(inspect).sum::<Result<usize>>())
    } else {
        charts.iter().map(inspect).sum()
    }
}

fn unwrap_pixels(
    t: &Topology,
    c: &MapOptions,
    pool: Option<&ThreadPool>,
    token: &AtomicBool,
) -> Result<MapResult> {
    let r = unwrapping::unwrap_with_pool(
        &t.mesh,
        c.mode,
        pool,
        unwrapping::SolverProfile::Indexed,
        token,
    )?;
    let mut out = MapResult {
        uvs: r.uvs,
        chart_ids: r.chart_ids,
        repaired_triangles: r.repaired_triangles,
        repaired_area: r.repaired_area,
        ..Default::default()
    };
    for chart in edit::charts(&out.chart_ids) {
        check_cancel(token)?;
        let rot = if c.align_world_up {
            edit::world_up(t, &chart, &out.uvs)
        } else {
            DVec2::X
        };
        let scale = edit::density(t, c, &chart, &out.uvs)?;
        for i in chart {
            for p in &mut out.uvs[3 * i..3 * i + 3] {
                *p = rot.rotate(*p) * scale;
            }
        }
    }
    Ok(out)
}
