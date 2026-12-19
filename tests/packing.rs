use glam::DVec2 as V;
use std::sync::atomic::AtomicBool;
use uv_tools::{
    error::UvError,
    packing::{PackOptions, PackResult, pack},
    types::{PackMethod, RotationMode, UpperBoundReason, UvChart},
    validation::{UvTriangle, ValidationOptions, validate},
};
fn rect(x: f64, y: f64, w: f64, h: f64) -> UvChart {
    let a = V::new(x, y);
    let b = a + w * V::X;
    let d = a + h * V::Y;
    let c = b + h * V::Y;
    UvChart {
        points: vec![a, b, c, a, c, d],
        weight: 1.,
    }
}
fn settings() -> PackOptions {
    PackOptions {
        workers: 1,
        max_attempts: 32,
        target_percent: 100.,
        max_seconds: 10.,
        ..Default::default()
    }
}
fn run(c: &[UvChart], o: &PackOptions) -> PackResult {
    let r = pack(c, o, &AtomicBool::new(false)).unwrap();
    assert!(r.fill_percent > 0. && r.fill_percent <= r.upper_bound_percent + 0.0001);
    assert!(r.completed <= r.attempts && r.attempts <= o.max_attempts);
    assert_eq!(r.placements.len(), c.len());
    r
}
#[test]
fn large_origins_and_fixed_rotation() {
    let c = [rect(1e14, 1e14, 1., 1.), rect(-1e14, 1e14, 1., 1.)];
    let o = PackOptions {
        width: 2048,
        height: 1024,
        rotation: RotationMode::Fixed,
        ..settings()
    };
    let r = run(&c, &o);
    assert!(r.fill_percent > 95.);
    assert_eq!(r.placements[0].scaled_rot.y, 0.);
}
#[test]
fn many_charts_and_replay() {
    let mut o = PackOptions {
        workers: 2,
        max_attempts: 8,
        ..settings()
    };
    for n in [4095, 4096, 4097, 32768, 65536] {
        let c: Vec<_> = (0..n).map(|_| rect(0., 0., 1., 1.)).collect();
        let a = run(&c, &o);
        assert!(a.fill_percent > 0.);
        assert_eq!(a.attempts, 1);
        assert_eq!(a.workers_used, 1);
        assert_eq!(a.upper_bound_reason, UpperBoundReason::SquareGrid);
        assert_eq!(a.method, PackMethod::SquareGrid);
    }
    o.max_attempts = 12;
    let c: Vec<_> = (1..25).map(|i| rect(0., 0., i as f64, 1.)).collect();
    let a = run(&c, &o);
    let b = run(&c, &o);
    assert_eq!(a.fill_percent, b.fill_percent);
    for (a, b) in a.placements.iter().zip(b.placements) {
        assert_eq!(a.offset, b.offset);
        assert_eq!(a.scaled_rot, b.scaled_rot)
    }
}
#[test]
fn invalid_and_cancelled() {
    let mut c = rect(0., 0., 1., 1.);
    assert!(pack(&[rect(0., 0., 1., 1.)], &settings(), &AtomicBool::new(true)).is_err());
    c.points[0] = V::NAN;
    assert!(pack(&[c], &settings(), &AtomicBool::new(false)).is_err());
    let o = PackOptions {
        width: 32,
        height: 32,
        padding: 15,
        ..settings()
    };
    assert!(
        pack(
            &[rect(0., 0., 1., 1.), rect(0., 0., 1., 1.)],
            &o,
            &AtomicBool::new(false)
        )
        .is_err()
    );
}

fn frame(shift: V) -> [UvChart; 2] {
    let mut frame = rect(shift.x, shift.y, 10., 1.);
    for (x, y, w, h) in [(0., 9., 10., 1.), (0., 1., 1., 8.), (9., 1., 1., 8.)] {
        frame
            .points
            .extend(rect(x + shift.x, y + shift.y, w, h).points);
    }
    [frame, rect(-shift.y, shift.x, 7.94, 7.94)]
}

#[test]
fn narrow_cavity_and_translated_cavity() {
    for shift in [V::ZERO, V::new(17., -35.)] {
        let charts = frame(shift);
        let options = PackOptions {
            max_attempts: 120,
            target_percent: 90.,
            ..settings()
        };
        let result = run(&charts, &options);
        assert!(result.fill_percent > 90., "{result:?}");
        assert_eq!(result.method, PackMethod::Contours);
        assert_eq!(result.workers_used, 1);
        assert_ne!(result.upper_bound_reason, UpperBoundReason::RectangleArea);
    }
}
#[test]
fn boxes_only_excludes_cavities() {
    let result = run(
        &frame(V::ZERO),
        &PackOptions {
            boxes_only: true,
            ..settings()
        },
    );
    assert_eq!(result.upper_bound_reason, UpperBoundReason::RectangleArea);
    assert!(result.fill_percent < 50.);
    assert!(matches!(
        result.method,
        PackMethod::Shelf | PackMethod::MaxRects
    ));
}

#[test]
fn rotation_modes_and_diagonal_search() {
    let strip = [rect(0., 0., 10., 0.5)];
    let auto = run(
        &strip,
        &PackOptions {
            workers: 12,
            ..settings()
        },
    );
    assert_eq!(auto.method, PackMethod::SingleChart);
    assert_eq!(auto.workers_used, 1);
    assert_eq!(auto.upper_bound_reason, UpperBoundReason::ChartExtent);
    assert_eq!(auto.limiting_chart, Some(0));
    assert!(auto.fill_percent > 8. && auto.fill_percent < 10.);
    let fixed = run(
        &strip,
        &PackOptions {
            rotation: RotationMode::Fixed,
            ..settings()
        },
    );
    assert_eq!(fixed.placements[0].scaled_rot.y, 0.);
    assert!(fixed.fill_percent < 5.);
    let portrait = [rect(0., 0., 1., 2.)];
    let quarter = run(
        &portrait,
        &PackOptions {
            height: 1024,
            rotation: RotationMode::Quarter,
            ..settings()
        },
    );
    assert_eq!(quarter.placements[0].scaled_rot.x, 0.);
    assert!(quarter.fill_percent > 95.);
    let wide = run(
        &vec![portrait[0].clone(); 4],
        &PackOptions {
            height: 1024,
            ..settings()
        },
    );
    assert!(wide.fill_percent > 95.);
}

#[test]
fn weighted_transforms_validate_in_both_precisions() {
    let mut charts = vec![
        rect(3., 2., 2., 1.),
        rect(0., 0., 1., 1.),
        rect(-5., 1., 1., 2.),
    ];
    charts[0].weight = 1.6;
    charts[1].points.truncate(3);
    charts[2].weight = 0.8;
    let options = PackOptions {
        width: 384,
        height: 256,
        padding: 3,
        ..settings()
    };
    let layout = run(&charts, &options);
    let size = V::new(384., 256.);
    for rounded in [false, true] {
        let mut triangles = Vec::new();
        for (i, (chart, p)) in charts.iter().zip(&layout.placements).enumerate() {
            let origin = chart.points[0];
            assert_eq!(p.transform_point(origin, origin), p.offset);
            assert!((p.scaled_rot.length() - chart.weight * layout.scale_px_per_unit).abs() < 1e-9);
            for t in chart.points.chunks_exact(3) {
                let points = std::array::from_fn(|j| {
                    if rounded {
                        p.to_uv(t[j], origin, size).as_vec2().as_dvec2() * size
                    } else {
                        p.transform_point(t[j], origin)
                    }
                });
                triangles.push(UvTriangle {
                    points,
                    chart_id: i as i32,
                })
            }
        }
        let report = validate(
            &triangles,
            &ValidationOptions {
                width: size.x,
                height: size.y,
                padding: 3.,
                ..Default::default()
            },
            None,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(report.is_valid());
        assert!((layout.fill_percent - report.total_area * 100. / (size.x * size.y)).abs() < 1e-5);
    }
}

#[test]
fn typed_errors_and_self_overlap() {
    let token = AtomicBool::new(false);
    let unit = rect(0., 0., 1., 1.);
    assert_eq!(
        pack(&[], &settings(), &token).unwrap_err(),
        UvError::InvalidInput
    );
    for bad in [
        PackOptions {
            workers: 0,
            ..settings()
        },
        PackOptions {
            max_seconds: f64::NAN,
            ..settings()
        },
        PackOptions {
            padding: i32::MAX,
            ..settings()
        },
    ] {
        assert_eq!(
            pack(std::slice::from_ref(&unit), &bad, &token).unwrap_err(),
            UvError::InvalidInput
        );
    }
    let mut flat = unit.clone();
    flat.points[0] = flat.points[1];
    assert_eq!(
        pack(&[flat], &settings(), &token).unwrap_err(),
        UvError::DegenerateGeometry
    );
    let mut overlap = unit.clone();
    overlap.points.extend_from_within(..3);
    assert_eq!(
        pack(&[overlap], &settings(), &token).unwrap_err(),
        UvError::NoValidLayout
    );
    assert_eq!(
        pack(&[unit], &settings(), &AtomicBool::new(true)).unwrap_err(),
        UvError::Cancelled
    );
}

#[test]
fn unequal_rectangles_still_pack_without_grid_proof() {
    let pair = run(
        &[rect(0., 0., 1., 1.), rect(0., 0., 0.91, 0.91)],
        &settings(),
    );
    assert!(pair.fill_percent > 49.);
    let panels = run(
        &(0..5)
            .map(|i| rect(0., 0., 2., 1. + i as f64 * 1e-9))
            .collect::<Vec<_>>(),
        &settings(),
    );
    assert!(panels.fill_percent > 61., "{panels:?}");
}
