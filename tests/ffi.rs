use std::{
    mem::{align_of, offset_of, size_of},
    ptr::{null, null_mut},
    sync::atomic::AtomicBool,
};
use uv_tools::{
    error::{UvError, UvStatus},
    *,
};

#[test]
fn version_layouts_and_error_mapping() {
    assert_eq!(uv_tools_version(), 0x0001_0002);
    macro_rules! layout {
        ($name:ty,$size:expr,$alignment:expr,$($field:ident=$offset:expr),+) => {{
            assert_eq!(size_of::<$name>(),$size);
            assert_eq!(align_of::<$name>(),$alignment);
            $(assert_eq!(offset_of!($name,$field),$offset);)+
        }}
    }
    layout!(
        FfiUnwrapConfig,
        32,
        8,
        mode = 0,
        workers = 4,
        hard_angle_deg = 8,
        source_width = 16,
        source_height = 24
    );
    layout!(
        FfiUnwrapStats,
        32,
        8,
        chart_count = 0,
        repaired_triangles = 4,
        repaired_area = 8,
        seam_metres = 16,
        elapsed_ms = 24
    );
    layout!(
        FfiPackConfig,
        48,
        8,
        width = 0,
        height = 4,
        padding = 8,
        workers = 12,
        seed = 16,
        max_attempts = 20,
        rotation = 24,
        boxes_only = 28,
        max_seconds = 32,
        target_percent = 40
    );
    layout!(
        FfiPlacement,
        32,
        8,
        rot_cos_scale = 0,
        rot_sin_scale = 8,
        offset_x = 16,
        offset_y = 24
    );
    layout!(
        FfiPackStats,
        80,
        8,
        scale_px_per_unit = 0,
        fill_percent = 8,
        upper_bound_percent = 16,
        elapsed_ms = 24,
        first_solution_ms = 32,
        best_solution_ms = 40,
        attempts = 48,
        completed = 52,
        history_len = 56,
        stop_reason = 60,
        upper_bound_reason = 64,
        limiting_chart = 68,
        method = 72,
        workers_used = 76
    );
    layout!(
        FfiValidationConfig,
        40,
        8,
        width = 0,
        height = 8,
        padding = 16,
        budget = 24,
        self_only = 28,
        check_bounds = 32
    );
    layout!(
        FfiConflictPair,
        12,
        4,
        triangle_a = 0,
        triangle_b = 4,
        is_overlap = 8
    );
    layout!(
        FfiValidationSummary,
        40,
        8,
        overlaps = 0,
        padding_violations = 4,
        collapsed = 8,
        outside = 12,
        exact_tests = 16,
        broad_tests = 20,
        example_count = 24,
        incomplete = 28,
        total_area = 32
    );

    layout!(
        FfiMapConfig,
        336,
        8,
        struct_size = 0,
        mapping = 4,
        mode = 8,
        workers = 12,
        width_px = 16,
        height_px = 20,
        keep_index_seams = 24,
        split_materials = 28,
        use_input_uv_seams = 32,
        fallback = 36,
        align_world_up = 40,
        align = 44,
        normalize_density = 48,
        flip_u = 52,
        flip_v = 56,
        trim_enabled = 60,
        trim_axis = 64,
        trim_fit = 68,
        stack = 72,
        active_edge = 76,
        mesh_count = 84,
        hard_angle_deg = 88,
        pixels_per_metre = 96,
        tile_origin = 104,
        u_axis = 128,
        v_axis = 152,
        axis = 176,
        seam_direction = 200,
        radius = 224,
        circumference_repeats = 232,
        scale = 240,
        rotate_deg = 256,
        trim_rect = 264,
        trim_inset_px = 296,
        offset_px = 304,
        offset_uv = 320
    );
    layout!(
        FfiMapInput,
        80,
        8,
        struct_size = 0,
        vertex_count = 4,
        index_count = 8,
        seam_edge_count = 12,
        positions = 16,
        indices = 24,
        input_uv = 32,
        dest_uv = 40,
        slots = 48,
        selected = 56,
        seam_mask = 64,
        seam_edges = 72
    );
    layout!(
        FfiMapStats,
        96,
        8,
        topology_ms = 0,
        mapping_ms = 8,
        edit_ms = 16,
        audit_ms = 24,
        elapsed_ms = 32,
        seam_metres = 40,
        repaired_area = 48,
        charts = 56,
        repaired_triangles = 60,
        applied_seams = 64,
        additional_seams = 68,
        recovered_quads = 72,
        strip_count = 76,
        fallback_triangles = 80,
        self_overlaps = 84,
        intentional_stacks = 88
    );
    layout!(
        FfiMapOutput,
        48,
        8,
        struct_size = 0,
        uv_capacity = 4,
        chart_capacity = 8,
        group_capacity = 12,
        uvs = 16,
        chart_ids = 24,
        groups = 32,
        stats = 40
    );
    assert_eq!(UvStatus::from(UvError::WorkerSetupFailed) as i32, 5);
    assert_eq!(UvStatus::from(UvError::StripRejected) as i32, 6);
    assert_eq!(UvStatus::from(UvError::InvalidActiveEdge) as i32, 7);
    assert_eq!(UvStatus::from(UvError::TrimOutOfBounds) as i32, 8);
    assert_eq!(UvStatus::Panic as i32, 99);
}

const XYZUV: [f64; 15] = [0., 0., 0., 0., 0., 1., 0., 0., 1., 0., 0., 1., 0., 0., 1.];
const XY: [f64; 6] = [0., 0., 1., 0., 0., 1.];
fn unwrap_options() -> FfiUnwrapConfig {
    FfiUnwrapConfig {
        mode: 2,
        workers: 1,
        hard_angle_deg: 65.,
        source_width: 1.,
        source_height: 1.,
    }
}
fn pack_options() -> FfiPackConfig {
    FfiPackConfig {
        width: 128,
        height: 128,
        padding: 1,
        workers: 4,
        seed: 37,
        max_attempts: 4,
        rotation: 0,
        boxes_only: 0,
        max_seconds: 3.,
        target_percent: 100.,
    }
}
fn validation_options() -> FfiValidationConfig {
    FfiValidationConfig {
        width: 128.,
        height: 128.,
        padding: 0.,
        budget: 100,
        self_only: 0,
        check_bounds: 1,
    }
}

#[test]
fn unwrap_configs_invalid_and_degenerate() {
    let mut uv = [-1.; 7];
    let mut ids = [-1; 2];
    let mut stats = FfiUnwrapStats::default();
    for mode in [0, 1, 2, 3] {
        let config = FfiUnwrapConfig {
            mode,
            ..unwrap_options()
        };
        let status = unsafe {
            uv_tools_unwrap(
                &config,
                3,
                XYZUV.as_ptr(),
                [0; 6].as_ptr(),
                uv.as_mut_ptr(),
                ids.as_mut_ptr(),
                &mut stats,
                null(),
            )
        };
        assert_eq!(status, if mode == 3 { 1 } else { 0 });
    }
    assert_eq!(stats.chart_count, 1);
    assert_eq!(ids, [0, -1]);
    assert_eq!(&uv[..6], XY);
    assert_eq!(uv[6], -1.);
    let status = unsafe {
        uv_tools_unwrap(
            &unwrap_options(),
            3,
            [0.; 15].as_ptr(),
            [0; 6].as_ptr(),
            uv.as_mut_ptr(),
            ids.as_mut_ptr(),
            &mut stats,
            null(),
        )
    };
    assert_eq!(status, 4);
}

#[test]
fn pack_configs_and_bad_lengths() {
    let mut placement = FfiPlacement::default();
    let mut stats = FfiPackStats::default();
    let mut call = |rotation, count, points: &[f64; 6]| unsafe {
        uv_tools_pack(
            &FfiPackConfig {
                rotation,
                ..pack_options()
            },
            1,
            3,
            &count,
            &1.,
            points.as_ptr(),
            &mut placement,
            &mut stats,
            0,
            null_mut(),
            null(),
        )
    };
    assert_eq!(call(99, 3, &XY), 1);
    assert_eq!(call(0, 6, &XY), 1);
    assert_eq!(call(0, -1, &XY), 1);
    assert_eq!(call(0, 3, &[0.; 6]), 4);
    for mode in 0..=2 {
        assert_eq!(call(mode, 3, &XY), 0)
    }
    assert_eq!(stats.history_len, 0);
    assert_eq!(stats.workers_used, 1);
    assert_eq!(stats.method, 3);
    assert!(stats.fill_percent > 40. && placement.rot_cos_scale > 0.);
    assert_eq!(placement.rot_sin_scale, 0.);
}

#[test]
fn capacity_truncates_real_history_without_writing_past_end() {
    let options = FfiPackConfig {
        workers: 1,
        rotation: 2,
        max_seconds: 2.05,
        max_attempts: 0,
        ..pack_options()
    };
    let mut placements = [FfiPlacement::default(); 2];
    let mut stats = FfiPackStats::default();
    let mut history = [-1.; 2];
    let status = unsafe {
        uv_tools_pack(
            &options,
            2,
            6,
            [3, 3].as_ptr(),
            [1., 1.].as_ptr(),
            XY.repeat(2).as_ptr(),
            placements.as_mut_ptr(),
            &mut stats,
            1,
            history.as_mut_ptr(),
            null(),
        )
    };
    assert_eq!(status, 0);
    assert!(stats.elapsed_ms >= 2000.);
    assert_eq!(stats.history_len, 1);
    assert!(history[0] > 0. && history[0] <= stats.fill_percent);
    assert_eq!(history[1], -1.);
}

#[test]
fn impossible_gutter() {
    let options = FfiPackConfig {
        width: 32,
        height: 32,
        padding: 15,
        ..pack_options()
    };
    let mut placements = [FfiPlacement::default(); 2];
    let mut stats = FfiPackStats::default();
    let status = unsafe {
        uv_tools_pack(
            &options,
            2,
            6,
            [3, 3].as_ptr(),
            [1., 1.].as_ptr(),
            XY.repeat(2).as_ptr(),
            placements.as_mut_ptr(),
            &mut stats,
            0,
            null_mut(),
            null(),
        )
    };
    assert_eq!(status, 3);
}

#[test]
fn optional_outputs_and_conflict_witness() {
    let config = validation_options();
    let mut report = FfiValidationSummary::default();
    let data = XY.repeat(3);
    let ids = [0, 1, 2];
    let status = unsafe {
        uv_tools_validate(
            &config,
            3,
            data.as_ptr(),
            ids.as_ptr(),
            &mut report,
            0,
            null_mut(),
            null_mut(),
            null(),
        )
    };
    assert_eq!(status, 0);
    assert_eq!(
        (report.overlaps, report.example_count, report.total_area),
        (3, 0, 1.5)
    );
    let mut pairs = [FfiConflictPair::default(); 2];
    let mut flags = [9; 4];
    let status = unsafe {
        uv_tools_validate(
            &config,
            3,
            data.as_ptr(),
            ids.as_ptr(),
            &mut report,
            1,
            pairs.as_mut_ptr(),
            flags.as_mut_ptr(),
            null(),
        )
    };
    assert_eq!(status, 0);
    assert_eq!(report.example_count, 1);
    assert_eq!(pairs[0].is_overlap, 1);
    assert_eq!(pairs[1].is_overlap, 0);
    assert_eq!(flags, [1, 1, 1, 9]);
    let status = unsafe {
        uv_tools_validate(
            &FfiValidationConfig {
                budget: 1,
                ..config
            },
            3,
            data.as_ptr(),
            ids.as_ptr(),
            &mut report,
            0,
            null_mut(),
            null_mut(),
            null(),
        )
    };
    assert_eq!(status, 0);
    assert_eq!(report.incomplete, 1);
}

#[test]
fn null_required_buffers_and_impossible_sizes() {
    unsafe {
        uv_tools_token_cancel(null_mut());
        uv_tools_token_release(null_mut());
        assert_eq!(
            uv_tools_unwrap(
                null(),
                3,
                null(),
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
                null()
            ),
            1
        );
        assert_eq!(
            uv_tools_pack(
                null(),
                1,
                3,
                null(),
                null(),
                null(),
                null_mut(),
                null_mut(),
                0,
                null_mut(),
                null()
            ),
            1
        );
        assert_eq!(
            uv_tools_validate(
                null(),
                usize::MAX,
                null(),
                null(),
                null_mut(),
                0,
                null_mut(),
                null_mut(),
                null()
            ),
            1
        );
        assert_eq!(
            uv_tools_validate(
                &validation_options(),
                1,
                XY.as_ptr(),
                &0,
                &mut FfiValidationSummary::default(),
                1,
                null_mut(),
                null_mut(),
                null()
            ),
            1
        );
        assert_eq!(
            uv_tools_pack(
                &pack_options(),
                1,
                3,
                &3,
                &1.,
                XY.as_ptr(),
                &mut FfiPlacement::default(),
                &mut FfiPackStats::default(),
                1,
                null_mut(),
                null()
            ),
            1
        );
    }
}

fn statuses(token: *const AtomicBool) -> [i32; 3] {
    unsafe {
        [
            uv_tools_unwrap(
                &unwrap_options(),
                3,
                XYZUV.as_ptr(),
                [0; 6].as_ptr(),
                [0.; 6].as_mut_ptr(),
                &mut 0,
                &mut FfiUnwrapStats::default(),
                token,
            ),
            uv_tools_pack(
                &pack_options(),
                1,
                3,
                &3,
                &1.,
                XY.as_ptr(),
                &mut FfiPlacement::default(),
                &mut FfiPackStats::default(),
                0,
                null_mut(),
                token,
            ),
            uv_tools_validate(
                &validation_options(),
                1,
                XY.as_ptr(),
                &0,
                &mut FfiValidationSummary::default(),
                0,
                null_mut(),
                null_mut(),
                token,
            ),
        ]
    }
}
#[test]
fn token_lifetime_and_cancellation() {
    let token = uv_tools_token_create();
    assert!(!token.is_null());
    assert_eq!(statuses(token), [0; 3]);
    unsafe { uv_tools_token_cancel(token) }
    assert_eq!(statuses(token), [2; 3]);
    unsafe { uv_tools_token_release(token) }
}

const POSITIONS: [f64; 12] = [0., 0., 0., 2., 0., 0., 2., 1., 0., 0., 1., 0.];
const INDICES: [u32; 6] = [0, 1, 2, 0, 2, 3];
fn quad() -> FfiMapInput {
    FfiMapInput {
        vertex_count: 4,
        index_count: 6,
        positions: POSITIONS.as_ptr(),
        indices: INDICES.as_ptr(),
        ..Default::default()
    }
}
struct Buffers {
    uv: Vec<f64>,
    ids: Vec<i32>,
    groups: Vec<u32>,
    stats: FfiMapStats,
}
impl Buffers {
    fn new(n: usize) -> Self {
        Self {
            uv: vec![-99.; 2 * n],
            ids: vec![-99; n / 3],
            groups: vec![99; n],
            stats: FfiMapStats {
                charts: 99,
                ..Default::default()
            },
        }
    }
    fn output(&mut self) -> FfiMapOutput {
        FfiMapOutput {
            uv_capacity: self.uv.len() as u32,
            chart_capacity: self.ids.len() as u32,
            group_capacity: self.groups.len() as u32,
            uvs: self.uv.as_mut_ptr(),
            chart_ids: self.ids.as_mut_ptr(),
            groups: self.groups.as_mut_ptr(),
            stats: &mut self.stats,
            ..Default::default()
        }
    }
    fn unchanged(&self) {
        assert!(self.uv.iter().all(|&p| p == -99.));
        assert!(self.ids.iter().all(|&i| i == -99));
        assert!(self.groups.iter().all(|&i| i == 99));
        assert_eq!(
            self.stats,
            FfiMapStats {
                charts: 99,
                ..Default::default()
            }
        );
    }
}
#[test]
fn map_concatenates_meshes_and_preserves_unselected_destination() {
    let mut buffers = Buffers::new(12);
    let c = FfiMapConfig {
        mode: 3,
        mesh_count: 2,
        ..Default::default()
    };
    let dest = [-0., -1., 1., 2., 3., 4., 5., 6.];
    let second = FfiMapInput {
        selected: [1u8, 0].as_ptr(),
        dest_uv: dest.as_ptr(),
        ..quad()
    };
    let first = FfiMapInput {
        seam_edges: [2u32, 0].as_ptr(),
        seam_edge_count: 1,
        ..quad()
    };
    assert_eq!(
        unsafe { uv_tools_map(&c, [first, second].as_ptr(), &mut buffers.output(), null()) },
        0
    );
    assert_eq!(buffers.ids, [0, 1, 2, -1]);
    assert_eq!(buffers.stats.charts, 3);
    assert_eq!(buffers.stats.applied_seams, 1);
    assert_eq!(buffers.stats.seam_metres, 5f64.sqrt());
    assert_eq!(buffers.stats.repaired_area, 0.);
    assert_eq!(buffers.stats.self_overlaps, 0);
    assert_eq!(buffers.stats.additional_seams, 0);
    assert!(buffers.stats.elapsed_ms >= buffers.stats.mapping_ms);
    assert_eq!(buffers.uv[18].to_bits(), (-0f64).to_bits());
    assert_eq!(buffers.uv[19..], [-1., 3., 4., 5., 6.]);
    assert_ne!(buffers.groups[0], buffers.groups[3]);
    assert_ne!(buffers.groups[0], buffers.groups[6]);
    assert_ne!(buffers.groups[6], buffers.groups[9]);
    assert!(
        ((buffers.uv[2] - buffers.uv[0]).hypot(buffers.uv[3] - buffers.uv[1]) * 2048. - 512.).abs()
            < 1e-8
    );
}

#[test]
fn map_stacks_reversed_meshes_without_sharing_ids() {
    let c = FfiMapConfig {
        mapping: 7,
        mesh_count: 2,
        stack: 2,
        ..Default::default()
    };
    let uv = [0., 0., 1., 0., 1., 0.75, 0.125, 0.5];
    let moved = uv.map(|x| x + 2.);
    let reversed = [0u32, 2, 1, 0, 3, 2];
    let inputs = [
        FfiMapInput {
            input_uv: uv.as_ptr(),
            ..quad()
        },
        FfiMapInput {
            input_uv: moved.as_ptr(),
            indices: reversed.as_ptr(),
            ..quad()
        },
    ];
    let mut buffers = Buffers::new(12);
    assert_eq!(
        unsafe { uv_tools_map(&c, inputs.as_ptr(), &mut buffers.output(), null()) },
        0
    );
    assert_eq!(buffers.stats.intentional_stacks, 1);
    assert_eq!(buffers.ids, [0, 0, 1, 1]);
    assert_eq!(buffers.groups, [0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 7, 5]);
    for (p, id) in buffers.uv[12..].chunks_exact(2).zip(reversed) {
        let i = 2 * id as usize;
        assert_eq!(p, &uv[i..i + 2]);
    }
}

#[test]
fn map_rejects_malformed_descriptors_before_writing() {
    let c = FfiMapConfig::default();
    let m = quad();
    let mut b = Buffers::new(6);
    let mut o = b.output();
    let run = |config: &FfiMapConfig, input: &FfiMapInput, mut output: FfiMapOutput| unsafe {
        uv_tools_map(config, input, &mut output, null())
    };
    for cfg in [
        FfiMapConfig {
            struct_size: 1,
            ..c
        },
        FfiMapConfig { mesh_count: 0, ..c },
        FfiMapConfig {
            mesh_count: 129,
            ..c
        },
        FfiMapConfig { mapping: 8, ..c },
        FfiMapConfig { mode: 4, ..c },
        FfiMapConfig { flip_v: 2, ..c },
        FfiMapConfig { workers: 17, ..c },
        FfiMapConfig {
            pixels_per_metre: f64::NAN,
            ..c
        },
        FfiMapConfig {
            axis: [f64::INFINITY; 3],
            ..c
        },
        FfiMapConfig {
            scale: [0., 1.],
            ..c
        },
        FfiMapConfig {
            trim_rect: [f64::NAN; 4],
            ..c
        },
    ] {
        assert_eq!(run(&cfg, &m, o), 1);
    }
    let mut bad_points = POSITIONS;
    bad_points[0] = f64::NAN;
    for input in [
        FfiMapInput {
            struct_size: 0,
            ..m
        },
        FfiMapInput {
            index_count: 5,
            ..m
        },
        FfiMapInput {
            index_count: 1_500_003,
            ..m
        },
        FfiMapInput {
            vertex_count: 3_000_001,
            ..m
        },
        FfiMapInput {
            seam_edge_count: 1,
            ..m
        },
        FfiMapInput {
            positions: null(),
            ..m
        },
        FfiMapInput {
            positions: bad_points.as_ptr(),
            ..m
        },
        FfiMapInput {
            indices: [0, 1, 2, 0, 2, 4].as_ptr(),
            ..m
        },
        FfiMapInput {
            indices: null(),
            ..m
        },
        FfiMapInput {
            selected: [2, 1].as_ptr(),
            ..m
        },
        FfiMapInput {
            seam_mask: [8, 1].as_ptr(),
            ..m
        },
        FfiMapInput {
            input_uv: m.positions.cast::<u8>().wrapping_add(1).cast(),
            ..m
        },
        FfiMapInput {
            slots: m.indices.cast::<u8>().wrapping_add(1).cast(),
            ..m
        },
        FfiMapInput {
            seam_edges: [0, 4].as_ptr(),
            seam_edge_count: 1,
            ..m
        },
    ] {
        assert_eq!(run(&c, &input, o), 1);
    }
    for output in [
        FfiMapOutput {
            struct_size: 0,
            ..o
        },
        FfiMapOutput {
            uv_capacity: 11,
            ..o
        },
        FfiMapOutput {
            chart_capacity: 1,
            ..o
        },
        FfiMapOutput {
            group_capacity: 5,
            ..o
        },
        FfiMapOutput {
            uvs: null_mut(),
            ..o
        },
        FfiMapOutput {
            chart_ids: null_mut(),
            ..o
        },
        FfiMapOutput {
            stats: null_mut(),
            ..o
        },
        FfiMapOutput {
            groups: o.chart_ids.cast(),
            ..o
        },
        FfiMapOutput {
            uvs: o.uvs.cast::<u8>().wrapping_add(1).cast(),
            ..o
        },
        FfiMapOutput {
            uvs: m.positions.cast_mut(),
            ..o
        },
    ] {
        assert_eq!(run(&c, &m, output), 1);
    }
    unsafe {
        assert_eq!(uv_tools_map(null(), &m, &mut o, null()), 1);
        assert_eq!(uv_tools_map(&c, null(), &mut o, null()), 1);
        assert_eq!(uv_tools_map(&c, &m, null_mut(), null()), 1);
        let misaligned = std::ptr::from_ref(&c).cast::<u8>().wrapping_add(1).cast();
        assert_eq!(uv_tools_map(misaligned, &m, &mut o, null()), 1);
        assert_eq!(uv_tools_map(&c, &m, &mut o, &AtomicBool::new(true)), 2);
    }
    b.unchanged();
}

#[test]
fn map_distinguishes_errors_and_commits_only_complete_batches() {
    let c = FfiMapConfig {
        mapping: 6,
        ..Default::default()
    };
    let mut b = Buffers::new(12);
    let mut o = b.output();
    let m = quad();
    let single = FfiMapInput {
        index_count: 3,
        ..m
    };
    let active = FfiMapConfig {
        active_edge: [0, 2],
        ..c
    };
    let trim = FfiMapConfig {
        trim_enabled: 1,
        offset_px: [0., 1.],
        trim_fit: 3,
        ..c
    };
    let degenerate = FfiMapInput {
        indices: [0, 0, 0].as_ptr(),
        ..single
    };
    unsafe {
        assert_eq!(uv_tools_map(&c, &single, &mut o, null()), 6);
        assert_eq!(uv_tools_map(&active, &m, &mut o, null()), 7);
        assert_eq!(uv_tools_map(&trim, &m, &mut o, null()), 8);
        let batch = FfiMapConfig { mesh_count: 2, ..c };
        assert_eq!(
            uv_tools_map(&batch, [m, degenerate].as_ptr(), &mut o, null()),
            4
        );
        let big = FfiMapInput {
            vertex_count: 1_500_001,
            ..m
        };
        assert_eq!(uv_tools_map(&batch, [big, big].as_ptr(), &mut o, null()), 1);
    }
    b.unchanged();
}

#[test]
fn map_cancellation_during_large_call_leaves_all_buffers_untouched() {
    let indices = INDICES.repeat(100_000);
    let m = FfiMapInput {
        index_count: indices.len() as u32,
        indices: indices.as_ptr(),
        ..quad()
    };
    let mut b = Buffers::new(indices.len());
    let mut o = b.output();
    let token = AtomicBool::new(false);
    let c = FfiMapConfig {
        workers: 1,
        ..Default::default()
    };
    // Exclude thread startup latency from the in-flight cancellation test.
    let ready = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            ready.wait();
            std::thread::sleep(std::time::Duration::from_millis(5));
            token.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        ready.wait();
        assert_eq!(unsafe { uv_tools_map(&c, &m, &mut o, &token) }, 2);
    });
    b.unchanged();
}
