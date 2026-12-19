use glam::DVec2 as V;
use std::sync::atomic::AtomicBool;
use uv_tools::{
    error::UvError,
    types::ValidationSummary,
    validation::{UvTriangle, ValidationOptions, validate},
};

fn triangle(points: [V; 3], chart_id: i32) -> UvTriangle {
    UvTriangle { points, chart_id }
}
fn inspect(triangles: &[UvTriangle], padding: f64) -> ValidationSummary {
    validate(
        triangles,
        &ValidationOptions {
            width: 8192.,
            height: 8192.,
            padding,
            ..Default::default()
        },
        None,
        &AtomicBool::new(false),
    )
    .unwrap()
}
fn quad(a: V, b: V, offset: V, id: i32) -> [UvTriangle; 2] {
    [
        triangle([a, b, b + offset], id),
        triangle([a, b + offset, a + offset], id),
    ]
}

#[test]
fn shared_edges_opposite_winding_and_euclidean_padding() {
    let mut pair = quad(V::splat(2.), V::new(8., 2.), V::Y * 4., 0);
    assert!(inspect(&pair, 2.).is_valid());
    pair[1].chart_id = 1;
    let report = inspect(&pair, 2.);
    assert_eq!((report.overlaps, report.padding_violations), (0, 1));
    assert!(!report.examples[0].is_overlap);
    let first = triangle([V::splat(2.), V::new(10., 2.), V::new(2., 10.)], 0);
    let mut opposite = first;
    opposite.points.reverse();
    assert_eq!(inspect(&[first, opposite], 0.).overlaps, 1);
    let gap = |x| {
        let p = V::splat(x);
        inspect(&[first, triangle([p, p + V::X * 2., p + V::Y * 2.], 1)], 2.)
    };
    assert!(gap(7.5).is_valid());
    assert_eq!(gap(7.4).padding_violations, 1);
}

#[test]
fn sliver_winding_and_bounds() {
    let thin = triangle([V::ZERO, V::X * 2048., V::Y * 1e-10], 1);
    assert_eq!(inspect(&[thin, thin], 0.).overlaps, 1);
    let ambiguous = triangle([V::ZERO, V::splat(2048.), V::new(1024., 1024. + 1e-12)], 1);
    for (shift, mut tri) in [ambiguous; 3].into_iter().enumerate() {
        tri.points.rotate_left(shift);
        assert_eq!(inspect(&[tri], 0.).collapsed, 1);
    }
    let outside = triangle([V::NEG_X, V::ZERO, V::Y], 0);
    let mut flags = [9; 2];
    let result = validate(
        &[outside, ambiguous],
        &Default::default(),
        Some(&mut flags),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(
        (result.collapsed, result.outside, result.total_area),
        (1, 1, 0.5)
    );
    assert_eq!(flags, [1, 1]);
    assert!(
        validate(
            &[outside],
            &ValidationOptions {
                check_bounds: false,
                ..Default::default()
            },
            None,
            &AtomicBool::new(false)
        )
        .unwrap()
        .is_valid()
    );
}

#[test]
fn self_only_skips_all_pairs_for_distinct_charts() {
    let mut faces: Vec<_> = (0..10_000)
        .map(|id| triangle([V::ZERO, V::X, V::Y], id))
        .collect();
    let options = ValidationOptions {
        self_only: true,
        ..Default::default()
    };
    let token = AtomicBool::new(false);
    for _ in 0..2 {
        let r = validate(&faces, &options, None, &token).unwrap();
        assert_eq!((r.broad_tests, r.exact_tests, r.collapsed), (0, 0, 0));
        assert_eq!(r.total_area, 5000.);
        faces.reverse();
    }
    faces[9].chart_id = 0;
    assert_eq!(
        validate(&faces[..10], &options, None, &token)
            .unwrap()
            .overlaps,
        1
    );
}

#[test]
fn self_only_ignores_collapsed_ids_but_keeps_flags_and_bounds() {
    let faces = [
        triangle([V::ZERO, V::X, V::Y], -1),
        triangle([V::ZERO; 3], -1),
        triangle([V::ZERO, V::NEG_X, V::Y], 0),
    ];
    let mut flags = [9; 3];
    let options = ValidationOptions {
        self_only: true,
        ..Default::default()
    };
    let r = validate(&faces, &options, Some(&mut flags), &AtomicBool::new(false)).unwrap();
    assert_eq!(
        (r.collapsed, r.outside, r.broad_tests, r.exact_tests),
        (1, 1, 0, 0)
    );
    assert_eq!(flags, [0, 1, 1]);
    assert_eq!(r.total_area, 1.);
}

#[test]
fn budget_examples_self_only_and_cancellation() {
    let first = triangle([V::ZERO, V::X, V::Y], i32::MIN);
    let second = UvTriangle {
        chart_id: i32::MAX,
        ..first
    };
    let token = AtomicBool::new(false);
    let local = ValidationOptions {
        self_only: true,
        ..Default::default()
    };
    assert!(
        validate(&[first, second], &local, None, &token)
            .unwrap()
            .is_valid()
    );
    let report = validate(
        &[first; 12],
        &ValidationOptions {
            budget: 2,
            max_examples: 1,
            ..local
        },
        None,
        &token,
    )
    .unwrap();
    assert!(report.incomplete && !report.is_valid());
    assert_eq!(
        (report.exact_tests, report.overlaps, report.examples.len()),
        (2, 2, 1)
    );
    assert_eq!(
        validate(&[first], &local, None, &AtomicBool::new(true)).unwrap_err(),
        UvError::Cancelled
    );
    assert_eq!(
        validate(&[first], &local, Some(&mut []), &token).unwrap_err(),
        UvError::InvalidInput
    );
    assert_eq!(
        validate(&[triangle([V::NAN, V::X, V::Y], 0)], &local, None, &token).unwrap_err(),
        UvError::InvalidInput
    );
}

fn grid(side: usize, step: f64) -> Vec<UvTriangle> {
    (0..side * side)
        .flat_map(|i| {
            let p = V::splat(3.) + step * V::new((i % side) as f64, (i / side) as f64);
            quad(p, p + V::X * step, V::Y * step, 0)
        })
        .collect()
}
#[test]
fn dense_subpixel_grid_and_mixed_charts() {
    let mut triangles = grid(45, 1. / 64.);
    let report = inspect(&triangles, 2.);
    assert!(report.is_valid() && report.broad_tests < 64 * triangles.len());
    triangles.extend(quad(V::splat(7.), V::new(8., 7.), V::Y, i32::MIN));
    assert!(inspect(&triangles, 2.).is_valid());
    let end = triangles.len();
    triangles[end - 2..].copy_from_slice(&quad(V::splat(4.), V::new(5., 4.), V::Y, i32::MIN));
    let near = inspect(&triangles, 2.);
    assert!(near.padding_violations > 0 && !near.incomplete && near.overlaps == 0);
    assert!(
        validate(
            &triangles,
            &ValidationOptions {
                padding: 2.,
                self_only: true,
                ..Default::default()
            },
            None,
            &AtomicBool::new(false)
        )
        .unwrap()
        .is_valid()
    );
}

#[test]
fn half_million_faces_padding_does_not_increase_work() {
    let triangles = grid(500, 1.);
    let plain = inspect(&triangles, 0.);
    let padded = inspect(&triangles, 2.);
    assert!(
        plain.is_valid() && padded.is_valid(),
        "{plain:?} {padded:?}"
    );
    assert_eq!(plain.total_area, 250000.);
    assert_eq!(
        (plain.broad_tests, plain.exact_tests),
        (padded.broad_tests, padded.exact_tests)
    );
    println!(
        "500k grid: {} broad, {} exact",
        plain.broad_tests, plain.exact_tests
    );
}

#[test]
fn oblique_strips_preserve_gutters_and_overlap_witnesses() {
    for rise in [4096., 2048.] {
        let strip = |i: usize, shift: f64, id| {
            let x = i as f64 + shift;
            let a = V::new(4. + x, 2005. - x);
            quad(a, a + V::new(4096., rise), V::new(1., -1.), id)
        };
        let mut triangles: Vec<_> = (0..2001).flat_map(|i| strip(i, 0., 0)).collect();
        let report = inspect(&triangles, 0.);
        assert!(
            report.is_valid() && report.broad_tests < 64 * triangles.len(),
            "{report:?}"
        );
        println!(
            "rise {rise}: {} broad, {} exact",
            report.broad_tests, report.exact_tests
        );
        assert_eq!(report.total_area, 2001. * (4096. + rise));
        for i in 1000..2001 {
            triangles[2 * i..2 * i + 2].copy_from_slice(&strip(i, 1.25, i32::MAX));
        }
        let exact = inspect(&triangles[1998..2002], 2.);
        let padded = inspect(&triangles, 2.);
        assert!(exact.padding_violations > 0 && !padded.incomplete && padded.overlaps == 0);
        assert_eq!(padded.padding_violations, exact.padding_violations);
        *triangles.last_mut().unwrap() = UvTriangle {
            chart_id: i32::MAX,
            ..triangles[0]
        };
        let mut flags = vec![0; triangles.len()];
        let collision = validate(
            &triangles,
            &ValidationOptions {
                width: 8192.,
                height: 8192.,
                ..Default::default()
            },
            Some(&mut flags),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(collision.overlaps, 1);
        assert!(!collision.incomplete && flags[0] == 1 && flags[flags.len() - 1] == 1);
    }
}

#[test]
fn shuffled_long_horizontal_strips() {
    let triangles: Vec<_> = (0..4097)
        .map(|i| {
            let y = 2. + 2. * ((i * 7919) % 4097) as f64;
            triangle([V::new(2., y), V::new(32766., y), V::new(2., y + 1.)], i)
        })
        .collect();
    assert!(
        validate(
            &triangles,
            &ValidationOptions {
                width: 32768.,
                height: 16384.,
                padding: 1.,
                ..Default::default()
            },
            None,
            &AtomicBool::new(false)
        )
        .unwrap()
        .is_valid()
    );
}
