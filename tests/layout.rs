//! Use small, asymmetric fixtures that expose a wrong turn or a lost member.
use glam::DVec2;
use std::sync::atomic::AtomicBool;
use uv_tools::{
    error::UvError,
    packing::{
        Distribution, GroupLayout, PackGroup, PackOptions, PackResult, inspect_layout,
        pack_constrained,
    },
    types::{RotationMode, UvChart},
};

fn rect(x: f64, y: f64, w: f64, h: f64) -> UvChart {
    let a = DVec2::new(x, y);
    let b = a + DVec2::X * w;
    let c = b + DVec2::Y * h;
    let d = a + DVec2::Y * h;
    // Start at the upper right so the first corner is not the lower bound.
    UvChart {
        points: vec![c, d, a, a, b, c],
        weight: 1.,
    }
}
fn options() -> PackOptions {
    PackOptions {
        width: 256,
        height: 128,
        workers: 1,
        padding: 4,
        max_attempts: 24,
        target_percent: 100.,
        ..Default::default()
    }
}
fn render(charts: &[UvChart], opts: &PackOptions, packed: &PackResult) -> Vec<UvChart> {
    let size = DVec2::new(opts.width as f64, opts.height as f64);
    charts
        .iter()
        .zip(&packed.placements)
        .map(|(c, p)| UvChart {
            points: c
                .points
                .iter()
                .map(|&pt| p.to_uv(pt, c.points[0], size).as_vec2().as_dvec2() * size)
                .collect(),
            weight: 1.,
        })
        .collect()
}
fn solve(charts: &[UvChart], groups: &[PackGroup]) -> Vec<UvChart> {
    let opts = options();
    let stop = AtomicBool::new(false);
    let packed = pack_constrained(charts, &opts, 2, groups, &stop).unwrap();
    assert_eq!(packed.placements.len(), charts.len());
    let stored = render(charts, &opts, &packed);
    let audit = inspect_layout(charts, &stored, &opts, 2, groups, &stop).unwrap();
    assert!(audit.charts.iter().all(|a| a.passed()), "{audit:?}");
    assert!(
        stored
            .iter()
            .flat_map(|c| &c.points)
            .all(|p| p.min_element() >= 2. && p.x <= 254. && p.y <= 126.)
    );
    stored
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 0.001, "{a} vs {b}");
}
fn arranged(layout: GroupLayout) -> PackGroup {
    PackGroup {
        charts: vec![2, 0, 1],
        layout,
        gap_px: Some(7.),
        ..Default::default()
    }
}
fn boards() -> [UvChart; 3] {
    [
        rect(8., 2., 10., 15.),
        rect(-4., -5., 5., 7.),
        rect(1., 8., 20., 8.),
    ]
}
#[test]
fn ordered_row_uses_pixel_gutters_and_top_alignment() {
    let g = PackGroup {
        align: DVec2::Y,
        ..arranged(GroupLayout::Row)
    };
    let c = solve(&boards(), &[g]);
    for (l, r) in [(2, 0), (0, 1)] {
        close(c[r].points[2].x - c[l].points[0].x, 7.008);
        close(c[r].points[0].y, c[l].points[0].y)
    }
}
#[test]
fn column_equally_distributes_centers_and_right_aligns() {
    let group = PackGroup {
        align: DVec2::X,
        distribute: Distribution::Centers,
        ..arranged(GroupLayout::Column)
    };
    let c = solve(&boards(), &[group]);
    let mid = |i: usize| (c[i].points[0].y + c[i].points[2].y) * 0.5;
    close(mid(0) - mid(2), mid(1) - mid(0));
    for (l, r) in [(2, 0), (0, 1)] {
        close(c[l].points[0].x, c[r].points[0].x);
        assert!(c[r].points[2].y - c[l].points[0].y >= 7.)
    }
}
#[test]
fn grid_uses_column_and_row_extents_including_last_partial_row() {
    let c = solve(&boards(), &[arranged(GroupLayout::Grid(2))]);
    close(c[2].points[2].x, c[1].points[2].x);
    close(c[2].points[2].y, c[0].points[2].y);
    close(c[1].points[2].y - c[0].points[0].y, 7.008);
    close(c[0].points[2].x - c[2].points[0].x, 7.008);
}
#[test]
fn preserve_uses_one_similarity_and_keeps_internal_padding() {
    let c = [rect(104., 11., 100., 50.), rect(0., 6., 100., 50.)];
    let g = PackGroup {
        layout: GroupLayout::Preserve,
        charts: vec![0, 1],
        ..Default::default()
    };
    let out = solve(&c, &[g]);
    let scale = (out[0].points[0].x - out[0].points[2].x) / 100.;
    let delta = out[0].points[0] - out[1].points[0];
    assert!(scale >= 1.);
    close(delta.x, 104. * scale);
    close(delta.y, 5. * scale);
}
#[test]
fn original_member_ids_protect_against_illegal_preserve_gutters() {
    let c = [rect(0., 0., 100., 50.), rect(100.1, 0., 100., 50.)];
    let g = PackGroup {
        layout: GroupLayout::Preserve,
        charts: vec![1, 0],
        ..Default::default()
    };
    let e = pack_constrained(&c, &options(), 2, &[g], &AtomicBool::new(false)).unwrap_err();
    assert_eq!(e.group, Some(0));
    assert_eq!(e.cause, UvError::NoValidLayout);
    assert_ne!(e.chart, e.other_chart)
}
#[test]
fn independent_turn_and_density_policies_with_a_cap() {
    let src = [
        rect(0., 0., 8., 32.),
        rect(0., 0., 8., 32.),
        rect(0., 0., 5., 5.),
    ];
    let groups = [
        PackGroup {
            charts: vec![0],
            density_scale: 0.5,
            ..Default::default()
        },
        PackGroup {
            charts: vec![1],
            rotation: RotationMode::Quarter,
            max_scale: Some(6.),
            ..Default::default()
        },
    ];
    let c = solve(&src, &groups);
    let h = |i: usize| (c[i].points[0] - c[i].points[4]).length();
    close(h(0) * 2., h(1));
    assert!(h(1) > 125. && h(1) <= 192.001);
    close(c[0].points[0].x, c[0].points[4].x);
    close(c[1].points[0].y, c[1].points[4].y);
    close((c[2].points[0] - c[2].points[4]).length() / 5., h(1) / 32.);
}
#[test]
fn free_chart_fits_inside_a_pinned_frame_even_below_the_skyline() {
    let c = [
        rect(2., 2., 252., 14.),
        rect(2., 112., 252., 14.),
        rect(2., 20., 36.25, 88.),
        rect(215.75, 20., 38.25, 88.),
        rect(0., 0., 160., 80.),
    ];
    let pins = PackGroup {
        layout: GroupLayout::Pinned,
        charts: vec![0, 1, 2, 3],
        ..Default::default()
    };
    for boxes_only in [false, true] {
        let opts = PackOptions {
            boxes_only,
            ..options()
        };
        let p = pack_constrained(
            &c,
            &opts,
            2,
            std::slice::from_ref(&pins),
            &AtomicBool::new(false),
        )
        .unwrap();
        let out = render(&c, &opts, &p);
        for i in 0..4 {
            assert_eq!(c[i].points, out[i].points)
        }
        assert!(
            out[4]
                .points
                .iter()
                .all(|p| p.x >= 42.25 && p.x <= 211.75 && p.y >= 20. && p.y <= 108.)
        );
        assert!(p.scale_px_per_unit > 1.);
    }
}
#[test]
fn all_pins_and_mixed_pin_conflicts_are_diagnosed() {
    let c = [rect(2., 2., 20., 20.), rect(26., 2., 20., 20.)];
    let pins = |id| PackGroup {
        layout: GroupLayout::Pinned,
        charts: vec![id],
        ..Default::default()
    };
    let groups = [pins(0), pins(1)];
    let out = solve(&c, &groups);
    assert_eq!(out[0].points, c[0].points);
    assert_eq!(out[1].points, c[1].points);
    let bad = [c[0].clone(), rect(25., 2., 20., 20.)];
    let e = pack_constrained(&bad, &options(), 2, &groups, &AtomicBool::new(false)).unwrap_err();
    assert!(e.group.is_some() && e.chart.is_some() && e.other_chart.is_some());
    assert_eq!(e.cause, UvError::InvalidInput)
}
#[test]
fn fail_closed_on_malformed_rules_and_cancellation() {
    let c = boards();
    for g in [
        arranged(GroupLayout::Grid(0)),
        PackGroup {
            charts: vec![0, 0],
            ..Default::default()
        },
        PackGroup {
            charts: vec![9],
            ..Default::default()
        },
        PackGroup {
            charts: vec![0],
            density_scale: f64::NAN,
            ..Default::default()
        },
        PackGroup {
            charts: vec![1],
            layout: GroupLayout::Pinned,
            rotation: RotationMode::Auto,
            ..Default::default()
        },
        PackGroup {
            gap_px: Some(1.),
            ..arranged(GroupLayout::Row)
        },
        PackGroup::default(),
    ] {
        let e = pack_constrained(&c, &options(), 2, &[g], &AtomicBool::new(false)).unwrap_err();
        assert_eq!(e.cause, UvError::InvalidInput);
        assert_eq!(e.group, Some(0))
    }
    assert_eq!(
        pack_constrained(&c, &options(), 2, &[], &AtomicBool::new(true))
            .unwrap_err()
            .cause,
        UvError::Cancelled
    )
}
#[test]
fn inspect_detects_independent_shape_density_alignment_and_rotation_errors() {
    let src = boards();
    let rules = [arranged(GroupLayout::Row)];
    let mut out = solve(&src, &rules);
    for p in &mut out[1].points {
        *p += DVec2::Y;
    }
    let audit = |o: &[UvChart]| {
        inspect_layout(&src, o, &options(), 2, &rules, &AtomicBool::new(false))
            .unwrap()
            .charts
    };
    assert!(audit(&out)[1].alignment_violation);
    for p in &mut out[0].points {
        *p = DVec2::Y.rotate(*p) * 0.5;
    }
    let a = audit(&out);
    assert!(a[0].rotation_violation && a[0].density_violation);
    out[1].points[1].x += 2.;
    assert!(audit(&out)[1].shape_violation);
}
