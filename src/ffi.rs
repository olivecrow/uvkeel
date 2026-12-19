//! C ABI v2, including the original v1 entry points. All caller buffers are borrowed for the duration of one call.
use crate::{
    MAX_CHARTS, MAX_TRIANGLES, check_cancel,
    error::{Result, UvError, UvStatus},
    mapping::{self, MAX_MESHES, MAX_VERTICES, MapOptions, MapResult, MeshInput},
    packing::{PackOptions, pack},
    types::{RotationMode, TriangleCorner, UnwrapMode, UvChart},
    unwrapping::{UnwrapOptions, unwrap},
    validation::{UvTriangle, ValidationOptions, validate},
};
use glam::{DVec2, DVec3};
use std::{
    panic::{UnwindSafe, catch_unwind},
    slice,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FfiUnwrapConfig {
    pub mode: i32,
    pub workers: i32,
    pub hard_angle_deg: f64,
    pub source_width: f64,
    pub source_height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FfiUnwrapStats {
    pub chart_count: i32,
    pub repaired_triangles: i32,
    pub repaired_area: f64,
    pub seam_metres: f64,
    pub elapsed_ms: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FfiPackConfig {
    pub width: i32,
    pub height: i32,
    pub padding: i32,
    pub workers: i32,
    pub seed: i32,
    pub max_attempts: i32,
    pub rotation: i32,
    pub boxes_only: i32,
    pub max_seconds: f64,
    pub target_percent: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FfiPlacement {
    pub rot_cos_scale: f64,
    pub rot_sin_scale: f64,
    pub offset_x: f64,
    pub offset_y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FfiPackStats {
    pub scale_px_per_unit: f64,
    pub fill_percent: f64,
    pub upper_bound_percent: f64,
    pub elapsed_ms: f64,
    pub first_solution_ms: f64,
    pub best_solution_ms: f64,
    pub attempts: i32,
    pub completed: i32,
    pub history_len: i32,
    pub stop_reason: i32,
    pub upper_bound_reason: i32,
    pub limiting_chart: i32,
    pub method: i32,
    pub workers_used: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FfiValidationConfig {
    pub width: f64,
    pub height: f64,
    pub padding: f64,
    pub budget: i32,
    pub self_only: i32,
    pub check_bounds: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FfiConflictPair {
    pub triangle_a: i32,
    pub triangle_b: i32,
    pub is_overlap: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FfiValidationSummary {
    pub overlaps: i32,
    pub padding_violations: i32,
    pub collapsed: i32,
    pub outside: i32,
    pub exact_tests: i32,
    pub broad_tests: i32,
    pub example_count: i32,
    pub incomplete: i32,
    pub total_area: f64,
}

#[unsafe(no_mangle)]
pub extern "C" fn uv_tools_version() -> u32 {
    0x0001_0002
}

#[unsafe(no_mangle)]
pub extern "C" fn uv_tools_token_create() -> *mut AtomicBool {
    Box::into_raw(Box::new(AtomicBool::new(false)))
}

/// # Safety
/// Pass null or a live token from uv_tools_token_create.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn uv_tools_token_cancel(token: *mut AtomicBool) {
    if let Some(flag) = unsafe { token.as_ref() } {
        flag.store(true, Ordering::Relaxed)
    }
}

/// # Safety
/// Pass null or a live token exactly once, after all users have returned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn uv_tools_token_release(token: *mut AtomicBool) {
    if !token.is_null() {
        drop(unsafe { Box::from_raw(token) })
    }
}

fn guard(operation: impl FnOnce() -> Result<()> + UnwindSafe) -> i32 {
    let status = match catch_unwind(operation) {
        Ok(Ok(())) => UvStatus::Ok,
        Ok(Err(error)) => error.into(),
        Err(_) => UvStatus::Panic,
    };
    status as i32
}

fn missing<T>(ptr: *const T) -> bool {
    ptr.is_null() || !ptr.is_aligned()
}
fn boolean(value: i32) -> Result<bool> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(UvError::InvalidInput),
    }
}
fn invalid_count(count: usize) -> bool {
    !(3..=MAX_TRIANGLES * 3).contains(&count) || !count.is_multiple_of(3)
}
static NEVER_CANCELLED: AtomicBool = AtomicBool::new(false);

/// # Safety
/// All nonempty arrays must be aligned, live and non-overlapping. For n
/// corners supply 5n doubles, 2n tags, 2n output doubles and n/3 IDs.
/// Config and stats each point to one object. Token may be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn uv_tools_unwrap(
    config: *const FfiUnwrapConfig,
    corner_count: usize,
    xyzuv: *const f64,
    tags: *const i32,
    out_uv: *mut f64,
    out_chart_ids: *mut i32,
    out_stats: *mut FfiUnwrapStats,
    token: *const AtomicBool,
) -> i32 {
    guard(|| {
        if invalid_count(corner_count)
            || missing(config)
            || missing(xyzuv)
            || missing(tags)
            || missing(out_uv)
            || missing(out_chart_ids)
            || missing(out_stats)
        {
            return Err(UvError::InvalidInput);
        }
        let start = Instant::now();
        let (config, source, tags, token) = unsafe {
            (
                &*config,
                slice::from_raw_parts(xyzuv, 5 * corner_count),
                slice::from_raw_parts(tags, 2 * corner_count),
                token.as_ref().unwrap_or(&NEVER_CANCELLED),
            )
        };
        check_cancel(token)?;
        let options = UnwrapOptions {
            // ABI 1 accepts only its original three modes.
            mode: match config.mode {
                0 => UnwrapMode::Auto,
                1 => UnwrapMode::Seams,
                2 => UnwrapMode::Planar,
                _ => return Err(UvError::InvalidInput),
            },
            workers: config.workers as usize,
            hard_angle_deg: config.hard_angle_deg,
            source_width: config.source_width,
            source_height: config.source_height,
        };
        let corners = source
            .chunks_exact(5)
            .zip(tags.chunks_exact(2))
            .map(|(v, t)| TriangleCorner {
                position: DVec3::from_slice(v),
                uv: DVec2::from_slice(&v[3..]),
                index: t[0],
                slot: t[1],
            })
            .collect::<Vec<_>>();
        let result = unwrap(&corners, &options, token)?;
        // Raw writes also support uninitialized output storage.
        unsafe {
            for (i, uv) in result.uvs.iter().enumerate() {
                out_uv.add(i * 2).write(uv.x);
                out_uv.add(i * 2 + 1).write(uv.y);
            }
            out_chart_ids
                .copy_from_nonoverlapping(result.chart_ids.as_ptr(), result.chart_ids.len());
            out_stats.write(FfiUnwrapStats {
                chart_count: result.chart_count as i32,
                repaired_triangles: result.repaired_triangles as i32,
                repaired_area: result.repaired_area,
                seam_metres: result.seam_metres,
                elapsed_ms: start.elapsed().as_secs_f64() * 1000.,
            });
        }
        Ok(())
    })
}

/// # Safety
/// Supply aligned disjoint arrays of chart_count counts, weights and placements,
/// 2*corner_count doubles and history_capacity output doubles (nullable if zero).
/// Config and stats each point to one object. Token may be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn uv_tools_pack(
    config: *const FfiPackConfig,
    chart_count: usize,
    corner_count: usize,
    chart_corner_counts: *const i32,
    weights: *const f64,
    xy: *const f64,
    out_placements: *mut FfiPlacement,
    out_stats: *mut FfiPackStats,
    history_capacity: usize,
    out_history: *mut f64,
    token: *const AtomicBool,
) -> i32 {
    guard(|| {
        if !(1..=MAX_CHARTS).contains(&chart_count)
            || invalid_count(corner_count)
            || missing(config)
            || missing(chart_corner_counts)
            || missing(weights)
            || missing(xy)
            || missing(out_placements)
            || missing(out_stats)
            || (history_capacity != 0 && missing(out_history))
        {
            return Err(UvError::InvalidInput);
        }
        let (config, counts, weights, coordinates, token) = unsafe {
            (
                &*config,
                slice::from_raw_parts(chart_corner_counts, chart_count),
                slice::from_raw_parts(weights, chart_count),
                slice::from_raw_parts(xy, 2 * corner_count),
                token.as_ref().unwrap_or(&NEVER_CANCELLED),
            )
        };
        check_cancel(token)?;
        let options = PackOptions {
            width: config.width,
            height: config.height,
            padding: config.padding,
            workers: config.workers as usize,
            seed: config.seed,
            max_attempts: config.max_attempts as usize,
            rotation: match config.rotation {
                0 => RotationMode::Auto,
                1 => RotationMode::Quarter,
                2 => RotationMode::Fixed,
                _ => return Err(UvError::InvalidInput),
            },
            boxes_only: boolean(config.boxes_only)?,
            max_seconds: config.max_seconds,
            target_percent: config.target_percent,
        };
        let mut charts = Vec::with_capacity(chart_count);
        let mut offset = 0;
        for (&count, &weight) in counts.iter().zip(weights) {
            if invalid_count(count as usize) {
                return Err(UvError::InvalidInput);
            }
            let end = offset + 2 * count as usize;
            let data = coordinates.get(offset..end).ok_or(UvError::InvalidInput)?;
            charts.push(UvChart {
                points: data.chunks_exact(2).map(DVec2::from_slice).collect(),
                weight,
            });
            offset = end;
        }
        if offset != coordinates.len() {
            return Err(UvError::InvalidInput);
        }
        let result = pack(&charts, &options, token)?;
        let history_len = result.history_by_second.len().min(history_capacity);
        unsafe {
            for (i, p) in result.placements.iter().enumerate() {
                out_placements.add(i).write(FfiPlacement {
                    rot_cos_scale: p.scaled_rot.x,
                    rot_sin_scale: p.scaled_rot.y,
                    offset_x: p.offset.x,
                    offset_y: p.offset.y,
                });
            }
            if history_len > 0 {
                out_history.copy_from_nonoverlapping(result.history_by_second.as_ptr(), history_len)
            }
            out_stats.write(FfiPackStats {
                scale_px_per_unit: result.scale_px_per_unit,
                fill_percent: result.fill_percent,
                upper_bound_percent: result.upper_bound_percent,
                elapsed_ms: result.elapsed_ms,
                first_solution_ms: result.first_solution_ms,
                best_solution_ms: result.best_solution_ms,
                attempts: result.attempts as i32,
                completed: result.completed as i32,
                history_len: history_len as i32,
                stop_reason: result.stop_reason as i32,
                upper_bound_reason: result.upper_bound_reason as i32,
                limiting_chart: result.limiting_chart.map_or(-1, |v| v as i32),
                method: result.method as i32,
                workers_used: result.workers_used as i32,
            });
        }
        Ok(())
    })
}

/// # Safety
/// For n triangles supply aligned disjoint arrays of 6n doubles, n IDs,
/// max_examples pairs (nullable if zero) and optionally n flag bytes.
/// Config and summary each point to one object. Token may be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn uv_tools_validate(
    config: *const FfiValidationConfig,
    triangle_count: usize,
    xy: *const f64,
    chart_ids: *const i32,
    out_summary: *mut FfiValidationSummary,
    max_examples: usize,
    out_examples: *mut FfiConflictPair,
    out_conflicts: *mut u8,
    token: *const AtomicBool,
) -> i32 {
    guard(|| {
        if !(1..=MAX_TRIANGLES).contains(&triangle_count)
            || missing(config)
            || missing(xy)
            || missing(chart_ids)
            || missing(out_summary)
            || (max_examples != 0 && missing(out_examples))
        {
            return Err(UvError::InvalidInput);
        }
        let (config, coordinates, ids, token) = unsafe {
            (
                &*config,
                slice::from_raw_parts(xy, 6 * triangle_count),
                slice::from_raw_parts(chart_ids, triangle_count),
                token.as_ref().unwrap_or(&NEVER_CANCELLED),
            )
        };
        check_cancel(token)?;
        if config.budget < 1 {
            return Err(UvError::InvalidInput);
        }
        let options = ValidationOptions {
            width: config.width,
            height: config.height,
            padding: config.padding,
            budget: config.budget as usize,
            max_examples,
            self_only: boolean(config.self_only)?,
            check_bounds: boolean(config.check_bounds)?,
        };
        let triangles = coordinates
            .chunks_exact(6)
            .zip(ids)
            .map(|(v, &chart_id)| UvTriangle {
                points: std::array::from_fn(|i| DVec2::from_slice(&v[2 * i..])),
                chart_id,
            })
            .collect::<Vec<_>>();
        let flags = if out_conflicts.is_null() {
            None
        } else {
            unsafe {
                out_conflicts.write_bytes(0, triangle_count);
                Some(slice::from_raw_parts_mut(out_conflicts, triangle_count))
            }
        };
        let result = validate(&triangles, &options, flags, token)?;
        unsafe {
            for (i, pair) in result.examples.iter().enumerate() {
                out_examples.add(i).write(FfiConflictPair {
                    triangle_a: pair.triangle_a as i32,
                    triangle_b: pair.triangle_b as i32,
                    is_overlap: i32::from(pair.is_overlap),
                });
            }
            out_summary.write(FfiValidationSummary {
                overlaps: result.overlaps as i32,
                padding_violations: result.padding_violations as i32,
                collapsed: result.collapsed as i32,
                outside: result.outside as i32,
                exact_tests: result.exact_tests as i32,
                broad_tests: result.broad_tests as i32,
                example_count: result.examples.len() as i32,
                incomplete: i32::from(result.incomplete),
                total_area: result.total_area,
            });
        }
        Ok(())
    })
}

#[test]
fn panic_is_contained_at_the_abi_boundary() {
    assert_eq!(guard(|| panic!("test panic")), UvStatus::Panic as i32);
}

fn unwrap_mode(value: i32) -> Result<UnwrapMode> {
    match value {
        0 => Ok(UnwrapMode::Auto),
        1 => Ok(UnwrapMode::Seams),
        2 => Ok(UnwrapMode::Planar),
        3 => Ok(UnwrapMode::Manual),
        _ => Err(UvError::InvalidInput),
    }
}

/// Counts and flags are u32. Active edge endpoints use concatenated vertex
/// indices, or [u32::MAX; 2] for automatic seed selection.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiMapConfig {
    pub struct_size: u32,
    pub mapping: u32,
    pub mode: u32,
    pub workers: u32,
    pub width_px: u32,
    pub height_px: u32,
    pub keep_index_seams: u32,
    pub split_materials: u32,
    pub use_input_uv_seams: u32,
    pub fallback: u32,
    pub align_world_up: u32,
    pub align: u32,
    pub normalize_density: u32,
    pub flip_u: u32,
    pub flip_v: u32,
    pub trim_enabled: u32,
    pub trim_axis: u32,
    pub trim_fit: u32,
    pub stack: u32,
    pub active_edge: [u32; 2],
    pub mesh_count: u32,
    pub hard_angle_deg: f64,
    pub pixels_per_metre: f64,
    pub tile_origin: [f64; 3],
    pub u_axis: [f64; 3],
    pub v_axis: [f64; 3],
    pub axis: [f64; 3],
    pub seam_direction: [f64; 3],
    pub radius: f64,
    pub circumference_repeats: f64,
    pub scale: [f64; 2],
    pub rotate_deg: f64,
    pub trim_rect: [f64; 4],
    pub trim_inset_px: f64,
    pub offset_px: [f64; 2],
    pub offset_uv: [f64; 2],
}
impl Default for FfiMapConfig {
    fn default() -> Self {
        let c = MapOptions::default();
        Self {
            struct_size: size_of::<Self>() as u32,
            mapping: c.mapping as u32,
            mode: c.mode as u32,
            workers: c.workers as u32,
            width_px: c.width_px,
            height_px: c.height_px,
            keep_index_seams: 0,
            split_materials: 0,
            use_input_uv_seams: 0,
            fallback: 0,
            align_world_up: 0,
            align: 0,
            normalize_density: 0,
            flip_u: 0,
            flip_v: 0,
            trim_enabled: 0,
            trim_axis: 0,
            trim_fit: c.trim_fit as u32,
            stack: 0,
            active_edge: [u32::MAX; 2],
            mesh_count: 1,
            hard_angle_deg: c.hard_angle_deg,
            pixels_per_metre: c.pixels_per_metre,
            tile_origin: c.tile_origin.to_array(),
            u_axis: c.u_axis.to_array(),
            v_axis: c.v_axis.to_array(),
            axis: c.axis.to_array(),
            seam_direction: c.seam_direction.to_array(),
            radius: 0.,
            circumference_repeats: 0.,
            scale: [1.; 2],
            rotate_deg: 0.,
            trim_rect: [0., 0., 1., 1.],
            trim_inset_px: 0.,
            offset_px: [0.; 2],
            offset_uv: [0.; 2],
        }
    }
}
impl TryFrom<&FfiMapConfig> for MapOptions {
    type Error = UvError;
    fn try_from(v: &FfiMapConfig) -> Result<Self> {
        if !(1..=MAX_MESHES as u32).contains(&v.mesh_count)
            || !v.trim_rect.into_iter().all(f64::is_finite)
        {
            return Err(UvError::InvalidInput);
        }
        let flag = |x: u32| boolean(x as i32);
        Ok(Self {
            mapping: v.mapping.try_into()?,
            mode: unwrap_mode(v.mode as i32)?,
            workers: v.workers as usize,
            width_px: v.width_px,
            height_px: v.height_px,
            keep_index_seams: flag(v.keep_index_seams)?,
            split_materials: flag(v.split_materials)?,
            use_input_uv_seams: flag(v.use_input_uv_seams)?,
            fallback: v.fallback.try_into()?,
            align_world_up: flag(v.align_world_up)?,
            align: v.align.try_into()?,
            normalize_density: flag(v.normalize_density)?,
            flip_u: flag(v.flip_u)?,
            flip_v: flag(v.flip_v)?,
            trim_axis: v.trim_axis.try_into()?,
            trim_fit: v.trim_fit.try_into()?,
            stack: v.stack.try_into()?,
            active_edge: (v.active_edge != [u32::MAX; 2]).then_some(v.active_edge.into()),
            hard_angle_deg: v.hard_angle_deg,
            pixels_per_metre: v.pixels_per_metre,
            tile_origin: v.tile_origin.into(),
            u_axis: v.u_axis.into(),
            v_axis: v.v_axis.into(),
            axis: v.axis.into(),
            seam_direction: v.seam_direction.into(),
            radius: v.radius,
            circumference_repeats: v.circumference_repeats,
            scale: v.scale.into(),
            rotate_deg: v.rotate_deg,
            trim_rect: flag(v.trim_enabled)?.then_some(v.trim_rect),
            trim_inset_px: v.trim_inset_px,
            offset_px: v.offset_px.into(),
            offset_uv: v.offset_uv.into(),
        })
    }
}
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiMapInput {
    pub struct_size: u32,
    pub vertex_count: u32,
    pub index_count: u32,
    pub seam_edge_count: u32,
    pub positions: *const f64,
    pub indices: *const u32,
    pub input_uv: *const f64,
    pub dest_uv: *const f64,
    pub slots: *const u32,
    pub selected: *const u8,
    pub seam_mask: *const u8,
    pub seam_edges: *const u32,
}
impl Default for FfiMapInput {
    fn default() -> Self {
        Self {
            struct_size: size_of::<Self>() as u32,
            vertex_count: 0,
            index_count: 0,
            seam_edge_count: 0,
            positions: std::ptr::null(),
            indices: std::ptr::null(),
            input_uv: std::ptr::null(),
            dest_uv: std::ptr::null(),
            slots: std::ptr::null(),
            selected: std::ptr::null(),
            seam_mask: std::ptr::null(),
            seam_edges: std::ptr::null(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FfiMapStats {
    pub topology_ms: f64,
    pub mapping_ms: f64,
    pub edit_ms: f64,
    pub audit_ms: f64,
    pub elapsed_ms: f64,
    pub seam_metres: f64,
    pub repaired_area: f64,
    pub charts: u32,
    pub repaired_triangles: u32,
    pub applied_seams: u32,
    pub additional_seams: u32,
    pub recovered_quads: u32,
    pub strip_count: u32,
    pub fallback_triangles: u32,
    pub self_overlaps: u32,
    pub intentional_stacks: u32,
}
impl FfiMapStats {
    fn add(&mut self, r: &MapResult) {
        self.topology_ms += r.topology_ms;
        self.mapping_ms += r.mapping_ms;
        self.edit_ms += r.edit_ms;
        self.audit_ms += r.audit_ms;
        self.seam_metres += r.seam_metres;
        self.repaired_area += r.repaired_area;
        self.charts += r.charts as u32;
        self.repaired_triangles += r.repaired_triangles as u32;
        self.applied_seams += r.applied_seams as u32;
        self.additional_seams += r.additional_seams as u32;
        self.recovered_quads += r.recovered_quads as u32;
        self.strip_count += r.strip_count as u32;
        self.fallback_triangles += r.fallback_triangles as u32;
        self.self_overlaps += r.self_overlaps as u32;
        self.intentional_stacks += r.intentional_stacks as u32;
    }
}

/// Capacities count scalar elements, including two doubles per UV.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiMapOutput {
    pub struct_size: u32,
    pub uv_capacity: u32,
    pub chart_capacity: u32,
    pub group_capacity: u32,
    pub uvs: *mut f64,
    pub chart_ids: *mut i32,
    pub groups: *mut u32,
    pub stats: *mut FfiMapStats,
}
impl Default for FfiMapOutput {
    fn default() -> Self {
        Self {
            struct_size: size_of::<Self>() as u32,
            uv_capacity: 0,
            chart_capacity: 0,
            group_capacity: 0,
            uvs: std::ptr::null_mut(),
            chart_ids: std::ptr::null_mut(),
            groups: std::ptr::null_mut(),
            stats: std::ptr::null_mut(),
        }
    }
}

// Range checks reject overflow and aliasing. The caller must still guarantee
// that the allocations are live and at least as long as their declared sizes.
type Buffer = std::ops::Range<usize>;
fn buffer<T>(p: *const T, n: usize) -> Result<Buffer> {
    let len = n.checked_mul(size_of::<T>()).ok_or(UvError::InvalidInput)?;
    if missing(p) || len > isize::MAX as usize {
        return Err(UvError::InvalidInput);
    }
    Ok(p.addr()..p.addr().checked_add(len).ok_or(UvError::InvalidInput)?)
}
fn disjoint(writes: &[Buffer], read: Buffer) -> Result<()> {
    if writes
        .iter()
        .any(|w| w.start < read.end && read.start < w.end)
    {
        return Err(UvError::InvalidInput);
    }
    Ok(())
}
unsafe fn header<T>(ptr: *const T) -> Result<()> {
    buffer(ptr, 1)?;
    if unsafe { ptr.cast::<u32>().read() } != size_of::<T>() as u32 {
        return Err(UvError::InvalidInput);
    }
    Ok(())
}
impl FfiMapInput {
    fn validate_buffers(&self, writes: &[Buffer]) -> Result<()> {
        let v = self.vertex_count as usize;
        let n = self.index_count as usize;
        disjoint(writes, buffer(self.positions, 3 * v)?)?;
        disjoint(writes, buffer(self.indices, n)?)?;
        for p in [self.input_uv, self.dest_uv] {
            if !p.is_null() {
                disjoint(writes, buffer(p, 2 * v)?)?;
            }
        }
        if !self.slots.is_null() {
            disjoint(writes, buffer(self.slots, n / 3)?)?;
        }
        for p in [self.selected, self.seam_mask] {
            if !p.is_null() {
                disjoint(writes, buffer(p, n / 3)?)?;
            }
        }
        if self.seam_edge_count != 0 || !self.seam_edges.is_null() {
            disjoint(
                writes,
                buffer(self.seam_edges, 2 * self.seam_edge_count as usize)?,
            )?;
        }
        Ok(())
    }

    // Rust tuples have no C layout guarantee. Copy just the explicit edges.
    unsafe fn edges(&self) -> Vec<(u32, u32)> {
        if self.seam_edge_count == 0 {
            return vec![];
        }
        unsafe { slice::from_raw_parts(self.seam_edges, 2 * self.seam_edge_count as usize) }
            .chunks_exact(2)
            .map(|e| (e[0], e[1]))
            .collect()
    }

    // SAFETY: validate_buffers checked the ranges. DVec2 and DVec3 have
    // repr(C) layout with two and three contiguous doubles respectively.
    unsafe fn mesh<'a>(&'a self, edges: &'a [(u32, u32)]) -> MeshInput<'a> {
        unsafe fn optional<'a, T>(p: *const T, n: usize) -> Option<&'a [T]> {
            (!p.is_null()).then(|| unsafe { slice::from_raw_parts(p, n) })
        }
        let n = self.index_count as usize;
        let v = self.vertex_count as usize;
        unsafe {
            MeshInput {
                positions: slice::from_raw_parts(self.positions.cast(), v),
                indices: slice::from_raw_parts(self.indices, n),
                input_uv: optional(self.input_uv.cast(), v),
                dest_uv: optional(self.dest_uv.cast(), v),
                slots: optional(self.slots, n / 3),
                selected: optional(self.selected, n / 3),
                seam_mask: optional(self.seam_mask, n / 3),
                seam_edges: edges,
            }
        }
    }
}

/// Map 1..=128 indexed meshes. A failure leaves all output storage untouched.
/// # Safety
/// Pass initialized, aligned config, output and config.mesh_count input descriptors.
/// Inputs borrow live arrays for the documented counts. Outputs must be writable,
/// disjoint from each other and from all inputs. Token is null or a live token.
/// No buffer may be modified during the call except through token cancellation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn uv_tools_map(
    config: *const FfiMapConfig,
    input: *const FfiMapInput,
    output: *mut FfiMapOutput,
    token: *const AtomicBool,
) -> i32 {
    guard(|| {
        let start = Instant::now();
        unsafe {
            header(config)?;
            header(output)?;
        }
        let (cfg, dst) = unsafe { (&*config, &*output) };
        let options = MapOptions::try_from(cfg)?;
        options.validate()?;
        let count = cfg.mesh_count as usize;
        let descriptors = buffer(input, count)?;
        let mut corners = 0;
        let mut vertices = 0;
        for i in 0..count {
            let ptr = unsafe { input.add(i) };
            unsafe {
                header(ptr)?;
            }
            let m = unsafe { &*ptr };
            if invalid_count(m.index_count as usize)
                || !(3..=MAX_VERTICES as u32).contains(&m.vertex_count)
                || m.seam_edge_count > m.index_count
            {
                return Err(UvError::InvalidInput);
            }
            corners += m.index_count as usize;
            vertices += m.vertex_count as usize;
            if corners > 3 * MAX_TRIANGLES || vertices > MAX_VERTICES {
                return Err(UvError::InvalidInput);
            }
        }
        if (dst.uv_capacity as usize) < 2 * corners
            || (dst.chart_capacity as usize) < corners / 3
            || (dst.group_capacity as usize) < corners
        {
            return Err(UvError::InvalidInput);
        }
        let writes = [
            buffer(dst.uvs, 2 * corners)?,
            buffer(dst.chart_ids, corners / 3)?,
            buffer(dst.groups, corners)?,
            buffer(dst.stats, 1)?,
        ];
        for (i, w) in writes.iter().enumerate() {
            disjoint(&writes[..i], w.clone())?;
        }
        disjoint(&writes, buffer(config, 1)?)?;
        disjoint(&writes, buffer(output, 1)?)?;
        disjoint(&writes, descriptors)?;
        if !token.is_null() {
            disjoint(&writes, buffer(token, 1)?)?;
        }
        let inputs = unsafe { slice::from_raw_parts(input, count) };
        for m in inputs {
            m.validate_buffers(&writes)?;
        }
        let cancel = unsafe { token.as_ref() }.unwrap_or(&NEVER_CANCELLED);
        check_cancel(cancel)?;
        let edges: Vec<_> = inputs.iter().map(|m| unsafe { m.edges() }).collect();
        let meshes: Vec<_> = inputs
            .iter()
            .zip(&edges)
            .map(|(m, e)| unsafe { m.mesh(e) })
            .collect();
        let results = mapping::map_batch(&meshes, &options, cancel)?;
        let mut stats = FfiMapStats::default();
        for r in &results {
            stats.add(r);
        }
        if !stats.seam_metres.is_finite() || !stats.repaired_area.is_finite() {
            return Err(UvError::InvalidInput);
        }
        check_cancel(cancel)?;
        // Commit only after every mesh, including its audit, succeeded.
        let mut offset = 0;
        for r in results {
            let n = r.uvs.len();
            unsafe {
                dst.uvs
                    .add(2 * offset)
                    .copy_from_nonoverlapping(r.uvs.as_ptr().cast(), 2 * n);
                dst.chart_ids
                    .add(offset / 3)
                    .copy_from_nonoverlapping(r.chart_ids.as_ptr(), n / 3);
                dst.groups
                    .add(offset)
                    .copy_from_nonoverlapping(r.groups.as_ptr(), n);
            }
            offset += n;
        }
        stats.elapsed_ms = start.elapsed().as_secs_f64() * 1000.;
        unsafe { dst.stats.write(stats) };
        Ok(())
    })
}
