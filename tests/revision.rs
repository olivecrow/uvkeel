use glam::{DVec2, DVec3};
use std::sync::atomic::AtomicBool;
use uv_tools::{
    error::UvError,
    packing::{self, PackOptions, Previous},
    quality::{self, Limits},
    regions,
    types::UvChart,
    unwrapping::relax::{self, Boundary, RelaxFace, RelaxOptions},
    validation::UvTriangle,
};
static RUN: AtomicBool = AtomicBool::new(false);

fn uv(chart_id: i32, x: f64, y: f64) -> UvTriangle {
    UvTriangle {
        points: [DVec2::ZERO, DVec2::X * x, DVec2::Y * y],
        chart_id,
    }
}
#[test]
fn local_islands_are_independent_and_distortion_needs_geometry() {
    let tris = [uv(11, 2., 1.), uv(30, 3., 3.)];
    let q = quality::measure(&tris, None, 1, &RUN).unwrap();
    assert_eq!(q.overlaps, 0);
    assert!(
        q.samples
            .iter()
            .all(|s| s.distortion.is_none() && s.surface_m2.is_none())
    );
    let surface = [[DVec3::ZERO, DVec3::X, DVec3::Y]; 2];
    let q = quality::measure(&tris, Some(&surface), 1, &RUN).unwrap();
    let d = q.samples[0].distortion.unwrap();
    assert!((d.axis_ratio - 2.).abs() < 1e-12);
    assert!((d.area_scale - 1.).abs() < 1e-12);
    assert!((d.compression - 2f64.sqrt()).abs() < 1e-12);
    assert_eq!(q.samples[1].distortion.unwrap().axis_ratio, 1.);
    assert!(quality::measure(&tris, Some(&surface[..1]), 1, &RUN).is_err());
}
#[test]
fn area_weights_count_large_faces_and_recover_local_stretch() {
    let mut tris = [uv(2, 1., 1.), uv(2, 3., 2.)];
    for p in &mut tris[1].points {
        *p += DVec2::splat(8.)
    }
    let surface = [
        [DVec3::ZERO, DVec3::X, DVec3::Y],
        [DVec3::ZERO, DVec3::X * 3., DVec3::Y],
    ];
    let q = quality::measure(&tris, Some(&surface), 100, &RUN).unwrap();
    let d = q.distribution(&[0, 1], |d| d.axis_ratio, 1.5).unwrap();
    assert_eq!((d.over_percent, d.worst, d.median, d.p99), (75., 1, 2., 2.));
    assert!(q.samples[1].distortion.unwrap().stretch > 1.);
    assert!(q.samples[0].distortion.unwrap().compression > 1.);
    assert!(q.samples[1].distortion.unwrap().exceeds(Limits::default()));
}
#[test]
fn overlap_examples_are_global_and_budget_failure_is_explicit() {
    let tris = [
        uv(32, 1., 1.),
        uv(8, 2., 2.),
        uv(32, 2., 2.),
        uv(7, -1., 1.),
        uv(32, 0., 1.),
    ];
    let q = quality::measure(&tris, None, 100, &RUN).unwrap();
    assert_eq!(q.pairs, [[0, 2]]);
    assert!(q.samples[0].overlapping && q.samples[2].overlapping);
    assert!(q.samples[3].flipped && q.samples[4].collapsed);
    let q = quality::measure(&[tris[0]; 5], None, 1, &RUN).unwrap();
    assert!(q.incomplete);
    assert_eq!(
        quality::measure(&tris, None, 100, &AtomicBool::new(true)).unwrap_err(),
        UvError::Cancelled
    );
}
fn patch() -> [RelaxFace; 4] {
    let a = [
        DVec2::ZERO,
        DVec2::X,
        DVec2::ONE,
        DVec2::Y,
        DVec2::splat(0.5),
    ];
    std::array::from_fn(|i| {
        let corners = [i, (i + 1) % 4, 4];
        RelaxFace {
            positions: corners.map(|k| a[k].extend(0.)),
            points: [a[i], a[(i + 1) % 4], DVec2::new(0.7, 0.45)],
            vertices: corners.map(|v| v as u32),
            weld: None,
            material: 0,
            seams: 0,
            pins: 0,
            soft: 0,
        }
    })
}
#[test]
fn fixed_boundary_improves_only_the_shared_interior() {
    let t = patch();
    let result = relax::relax_chart(&t, &RelaxOptions::default(), &RUN).unwrap();
    let p = result.points.unwrap();
    assert_eq!(result.fixed_vertices, 4);
    for i in 0..4 {
        assert_eq!(p[i][..2], t[i].points[..2]);
        assert_eq!(p[i][2], p[0][2]);
        assert!(p[i][2].distance(DVec2::splat(0.5)) < 0.01);
    }
}
#[test]
fn pins_cuts_materials_and_invalid_winding_do_not_move() {
    for kind in 0..4 {
        let mut t = patch();
        match kind {
            0 => t[0].pins = 4,
            1 => t[1].material = 1,
            2 => t[1].seams = 2,
            _ => t[0].points.swap(0, 1),
        }
        let result = relax::relax_chart(&t, &RelaxOptions::default(), &RUN).unwrap();
        assert!(result.points.is_none())
    }
}
#[test]
fn soft_boundary_is_selective_and_preserves_orientation_and_area() {
    let mut t = patch();
    t[0].soft = 1;
    let result = relax::relax_chart(
        &t,
        &RelaxOptions {
            boundary: Boundary::Fixed,
            ..Default::default()
        },
        &RUN,
    )
    .unwrap();
    assert_eq!((result.fixed_vertices, result.soft_vertices), (3, 1));
    let p = result.points.unwrap();
    let mut area = 0.;
    for (i, [a, b, c]) in p.into_iter().enumerate() {
        if i != 0 {
            assert_eq!(a, t[i].points[0])
        }
        let det = (b - a).perp_dot(c - a);
        assert!(det > 0.);
        area += 0.5 * det
    }
    assert!((area - 1.).abs() < 1e-8);
}
fn rect(x: f64, y: f64, w: f64, h: f64) -> UvChart {
    let p = DVec2::new(x, y);
    let (u, v) = (DVec2::X * w, DVec2::Y * h);
    UvChart {
        points: vec![p, p + u, p + v, p + u + v, p + v, p + u],
        weight: 1.,
    }
}
#[test]
fn reuse_tries_previous_placement_then_finds_a_gap_at_same_density() {
    let old = [rect(0., 0., 10., 12.), rect(0., 0., 8., 8.)];
    let atlas = [rect(24., 12., 10., 12.), rect(8., 12., 8., 8.)];
    let opts = PackOptions {
        width: 128,
        height: 64,
        padding: 4,
        workers: 1,
        max_attempts: 16,
        ..Default::default()
    };
    let prior: [_; 2] = std::array::from_fn(|i| {
        Some(Previous {
            reference: &old[i],
            stored: &atlas[i],
            changed: i == 1,
        })
    });
    let result = packing::reuse_layout(&old, &prior, &opts, 4, &[], &RUN).unwrap();
    assert_eq!(result.attempts, 0);
    let next = [old[0].clone(), rect(0., 0., 36., 16.)];
    let result = packing::reuse_layout(&next, &prior, &opts, 4, &[], &RUN).unwrap();
    assert!(result.attempts > 0);
    assert_eq!(result.stored[0].points, atlas[0].points);
    let p = &result.stored[1].points;
    assert!((p[0].distance(p[1]) - 36.).abs() < 1e-4);
    let blocked = [old[0].clone(), rect(0., 0., 130., 130.)];
    assert_eq!(
        packing::reuse_layout(&blocked, &prior, &opts, 4, &[], &RUN)
            .err()
            .unwrap()
            .cause,
        UvError::NoValidLayout
    );
}
#[test]
fn texel_runs_union_adjacent_faces_without_filling_a_hole() {
    let mut p = vec![];
    for c in [
        rect(0., 0., 6., 2.),
        rect(0., 4., 6., 2.),
        rect(0., 2., 2., 2.),
        rect(4., 2., 2., 2.),
    ] {
        p.extend(c.points)
    }
    let r = regions::coverage(&p, [6, 6], &RUN).unwrap();
    assert_eq!(r.texels, 32);
    assert_eq!(r.runs.len(), 8);
    assert_eq!(r.runs[2..4], [[2, 0, 2], [2, 4, 6]]);
}

#[test]
fn direction_is_area_weighted_and_atlas_neighbors_use_texel_gaps() {
    let square = rect(4., 5., 4., 4.);
    assert!(regions::major_axis(&square.points).is_none());
    let tall = rect(2., 3., 2., 10.);
    let axis = regions::major_axis(&tall.points).unwrap();
    assert!(axis.x.abs() < 1e-10 && axis.y.abs() > 0.99);
    let runs = vec![
        vec![[1, 0, 2]],
        vec![[1, 4, 7]],
        vec![[4, 1, 3]],
        vec![[10, 1, 3]],
    ];
    let mut neighbors = regions::texel_neighbors(&runs, 2, &RUN).unwrap();
    assert_eq!(
        neighbors.remove(0).into_iter().collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert!(neighbors.last().unwrap().is_empty());
    assert!(
        regions::texel_neighbors(&runs, 1, &RUN)
            .unwrap()
            .iter()
            .all(|r| r.is_empty())
    );
}

#[test]
fn reuse_keeps_the_outline_when_only_the_interior_changes() {
    let old = patch();
    let source = UvChart {
        points: old.iter().flat_map(|f| f.points).collect(),
        weight: 1.,
    };
    let origin = DVec2::splat(4.25);
    let size = DVec2::splat(128.);
    let stored = UvChart {
        points: source
            .points
            .iter()
            .map(|&p| ((p * 119.5 + origin) / size).as_vec2().as_dvec2() * size)
            .collect(),
        weight: 1.,
    };
    let prior = [Some(Previous {
        reference: &source,
        stored: &stored,
        changed: true,
    })];
    let mut current = source.clone();
    for tri in current.points.chunks_exact_mut(3) {
        tri[2] = DVec2::splat(0.5)
    }
    let opts = PackOptions {
        width: 128,
        height: 128,
        ..Default::default()
    };
    let result = packing::reuse_layout(&[current], &prior, &opts, 4, &[], &RUN).unwrap();
    for i in 0..12 {
        if i % 3 != 2 {
            assert_eq!(result.stored[0].points[i], stored.points[i])
        }
    }
    assert_eq!(result.attempts, 0);
}

#[test]
fn a_mirrored_chart_stays_mirrored_and_can_still_relax() {
    let mut t = patch();
    for f in &mut t {
        for v in &mut f.points {
            v.y = -v.y
        }
    }
    let result = relax::relax_chart(&t, &RelaxOptions::default(), &RUN).unwrap();
    let points = result.points.unwrap();
    for (i, [a, b, c]) in points.into_iter().enumerate() {
        assert_eq!(a, t[i].points[0]);
        assert!((b - a).perp_dot(c - a) < 0.);
        assert!(c.distance(DVec2::new(0.5, -0.5)) < 0.01);
    }
}

#[test]
fn a_larger_chart_slides_near_its_old_slot_without_crossing_the_atlas() {
    let old = [rect(0., 0., 8., 8.), rect(0., 0., 8., 8.)];
    let atlas = [rect(80., 80., 8., 8.), rect(92.5, 80., 8., 8.)];
    let prior: [_; 2] = std::array::from_fn(|i| {
        Some(Previous {
            reference: &old[i],
            stored: &atlas[i],
            changed: i == 1,
        })
    });
    let revised = [old[0].clone(), rect(0., 0., 12., 8.)];
    let opts = PackOptions {
        width: 128,
        height: 128,
        padding: 4,
        rotation: uv_tools::types::RotationMode::Fixed,
        workers: 1,
        max_attempts: 1,
        ..Default::default()
    };
    let result = packing::reuse_layout(&revised, &prior, &opts, 4, &[], &RUN).unwrap();
    assert_eq!(result.attempts, 1);
    assert_eq!(result.stored[0].points, atlas[0].points);
    let points = &result.stored[1].points;
    assert!(points[0].x >= 92.);
    assert!(
        points
            .iter()
            .zip(&atlas[1].points)
            .all(|(a, b)| a.distance(*b) < 4.1)
    );
}

#[test]
fn lock_topology_is_the_solver_topology_and_soft_never_overrides_a_pin() {
    let mut faces = patch();
    faces[0].soft = 1;
    faces[2].pins = 4;
    faces[3].seams = 2;
    faces[1].material = 3;
    let opts = RelaxOptions::default();
    let locks = relax::vertex_locks(&faces, &opts, &RUN).unwrap();
    assert_eq!(locks.vertices.len(), 5);
    let center = locks.faces[0][2];
    assert!(locks.faces.iter().all(|row| row[2] == center));
    let v = locks.vertices[center];
    assert!(v.pinned && v.material_boundary && v.seam && !v.boundary);
    let edge = locks.vertices[locks.faces[0][0]];
    assert!(edge.boundary && edge.seam && !edge.soft && !edge.fixed_boundary);
    let result = relax::relax_chart(&faces, &opts, &RUN).unwrap();
    assert_eq!(result.reason, "all_fixed");
    assert_eq!(
        result.fixed_vertices,
        locks.vertices.iter().filter(|v| v.is_fixed()).count()
    );
    assert_eq!(result.soft_vertices, 0);
    assert!(matches!(
        relax::vertex_locks(&faces, &opts, &AtomicBool::new(true)),
        Err(UvError::Cancelled)
    ));
}

#[test]
fn non_manifold_locks_take_precedence_over_soft_edges_in_any_face_order() {
    let mut faces = patch().to_vec();
    faces.push(faces[0]);
    let options = RelaxOptions {
        boundary: Boundary::Soft,
        ..Default::default()
    };
    for _ in 0..5 {
        let locks = relax::vertex_locks(&faces, &options, &RUN).unwrap();
        assert_eq!(
            locks
                .vertices
                .iter()
                .filter(|v| v.non_manifold_edge)
                .count(),
            3
        );
        for v in &locks.vertices {
            assert_eq!(v.is_fixed(), v.non_manifold_edge);
            assert_eq!(v.soft, !v.is_fixed());
        }
        let solved = relax::relax_chart(&faces, &options, &RUN).unwrap();
        assert_eq!((solved.fixed_vertices, solved.soft_vertices), (3, 2));
        faces.rotate_left(1);
    }
}

#[test]
fn lock_identity_uses_the_weld_and_both_uv_coordinates() {
    let mut faces = patch();
    for f in &mut faces {
        f.weld = Some(f.vertices);
    }
    faces[0].vertices[2] = 42;
    faces[0].pins = 4;
    let opts = RelaxOptions {
        boundary: Boundary::Free,
        ..Default::default()
    };
    let joined = relax::vertex_locks(&faces, &opts, &RUN).unwrap();
    assert_eq!(joined.faces[0][2], joined.faces[1][2]);
    assert!(joined.vertices[joined.faces[1][2]].pinned);
    faces[0].points[2].x += 0.01;
    let split = relax::vertex_locks(&faces, &opts, &RUN).unwrap();
    assert_ne!(split.faces[0][2], split.faces[1][2]);
    assert!(!split.vertices[split.faces[1][2]].pinned);
}
