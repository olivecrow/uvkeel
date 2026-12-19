use glam::{DVec2 as V, DVec3 as P};
use std::sync::atomic::AtomicBool;
use uv_tools::{
    error::UvError,
    types::{TriangleCorner, UnwrapMode},
    unwrapping::{UnwrapOptions, UnwrapResult, unwrap},
};

fn corner(position: P) -> TriangleCorner {
    TriangleCorner {
        position,
        uv: position.truncate(),
        ..Default::default()
    }
}
fn plane() -> Vec<TriangleCorner> {
    [
        P::ZERO,
        P::X,
        P::X + P::Y,
        P::new(-0., 0., 0.),
        P::X + P::Y,
        P::Y,
    ]
    .map(corner)
    .to_vec()
}
fn run(input: &[TriangleCorner], mode: UnwrapMode) -> UnwrapResult {
    unwrap(
        input,
        &UnwrapOptions {
            mode,
            workers: 1,
            ..Default::default()
        },
        &AtomicBool::new(false),
    )
    .unwrap()
}
fn assert_isometry(input: &[TriangleCorner], out: &UnwrapResult) {
    assert_eq!(input.len(), out.uvs.len());
    for (face, uv) in input.chunks_exact(3).zip(out.uvs.chunks_exact(3)) {
        for i in 0..3 {
            let j = (i + 1) % 3;
            let distance = face[i].position.distance(face[j].position);
            assert!((uv[i].distance(uv[j]) - distance).abs() < 1e-9);
        }
    }
}

#[test]
fn overflowing_edge_rejects_single_triangle() {
    for (x, y) in [(1e200, 1e-200), (1e-200, 1e200), (1e50, 1e-50)] {
        let corners = [P::ZERO, P::X * x, P::Y * y].map(corner);
        for mode in [UnwrapMode::Auto, UnwrapMode::Planar] {
            let options = UnwrapOptions {
                mode,
                ..Default::default()
            };
            assert_eq!(
                unwrap(&corners, &options, &AtomicBool::new(false)).unwrap_err(),
                UvError::DegenerateGeometry
            );
        }
    }
}

#[test]
fn plane_and_tagged_cuts() {
    let mut corners = plane();
    let result = run(&corners, UnwrapMode::Auto);
    assert_isometry(&corners, &result);
    assert_eq!(result.chart_ids, [0, 0]);
    assert_eq!(result.seam_metres, 0.);
    corners[3].uv.x += 1.;
    assert_eq!(run(&corners, UnwrapMode::Seams).chart_ids, [0, 1]);
    assert_eq!(run(&corners, UnwrapMode::Auto).chart_ids, [0, 0]);
    for c in &mut corners[3..] {
        c.slot = 2
    }
    for mode in [UnwrapMode::Auto, UnwrapMode::Planar] {
        let cut = run(&corners, mode);
        assert_eq!(cut.chart_ids, [0, 1]);
        assert_eq!(cut.seam_metres, 2f64.sqrt());
    }
    for c in &mut corners[3..] {
        c.slot = 0
    }
    corners[4].index = 7;
    assert_eq!(run(&corners, UnwrapMode::Auto).chart_count, 2);
}

#[test]
fn artist_coordinates_are_measured_in_non_square_source_pixels() {
    let mut input = plane();
    for corner in &mut input {
        corner.position.x *= 2.;
        corner.uv += V::new(0.25, 0.5);
    }
    let options = UnwrapOptions {
        mode: UnwrapMode::Seams,
        source_width: 2048.,
        source_height: 1024.,
        ..Default::default()
    };
    let result = unwrap(&input, &options, &AtomicBool::new(false)).unwrap();
    assert_eq!(result.chart_count, 1);
    assert_eq!(result.repaired_triangles, 0);
    for (corner, &uv) in input.iter().zip(&result.uvs) {
        assert_eq!(uv, corner.uv * V::new(2048., 1024.));
    }
    input[3].uv.x += 0.25;
    assert_eq!(
        unwrap(&input, &options, &AtomicBool::new(false))
            .unwrap()
            .chart_count,
        2
    );
}

#[test]
fn planar_shares_one_basis_and_separates_bends() {
    let mut input = plane();
    for corner in &mut input {
        let p = corner.position;
        corner.position = P::new(11. + p.x, 2. + p.y, 5. + p.x + p.y);
    }
    let result = run(&input, UnwrapMode::Planar);
    assert_eq!(result.chart_count, 1);
    assert_eq!(result.uvs[0], result.uvs[3]);
    assert_eq!(result.uvs[2], result.uvs[4]);
    assert_isometry(&input, &result);
    input[5].position.z += 1e-7;
    assert_eq!(run(&input, UnwrapMode::Planar).chart_count, 1);
    input[5].position.z += 0.25;
    let result = run(&input, UnwrapMode::Planar);
    assert_eq!(result.chart_count, 2);
    assert_isometry(&input, &result);
    let hard = UnwrapOptions {
        hard_angle_deg: 0.,
        ..Default::default()
    };
    assert_eq!(
        unwrap(&input, &hard, &AtomicBool::new(false))
            .unwrap()
            .chart_count,
        2
    );
}

#[test]
fn non_manifold_edges_do_not_weld_even_with_a_tagged_third_face() {
    let mut input = plane();
    input.extend_from_within(0..3);
    for mode in [UnwrapMode::Auto, UnwrapMode::Planar] {
        assert_eq!(run(&input, mode).chart_count, 3);
        input[6].index = 7;
        assert_eq!(run(&input, mode).chart_count, 3);
    }
}

#[test]
fn inputs_and_cancellation() {
    let token = AtomicBool::new(false);
    let mut input = plane();
    assert_eq!(
        unwrap(&input, &Default::default(), &AtomicBool::new(true)).unwrap_err(),
        UvError::Cancelled
    );
    for bad in [
        UnwrapOptions {
            source_width: 0.,
            ..Default::default()
        },
        UnwrapOptions {
            hard_angle_deg: 181.,
            ..Default::default()
        },
        UnwrapOptions {
            workers: 0,
            ..Default::default()
        },
    ] {
        assert_eq!(
            unwrap(&input, &bad, &token).unwrap_err(),
            UvError::InvalidInput
        );
    }
    input[0] = input[1];
    assert_eq!(
        unwrap(&input, &Default::default(), &token).unwrap_err(),
        UvError::DegenerateGeometry
    );
}
#[test]
fn developable_cylinder_and_closed_sphere() {
    let p = |i: usize| {
        let a = std::f64::consts::TAU * (i % 32) as f64 / 32.;
        P::new(a.cos(), a.sin(), 0.)
    };
    let mut tube = vec![];
    for i in 0..32 {
        let a = p(i);
        let b = p(i + 1);
        tube.extend([a, b, b + P::Z, a, b + P::Z, a + P::Z].map(corner))
    }
    let r = unwrap(
        &tube,
        &UnwrapOptions {
            workers: 2,
            ..Default::default()
        },
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(r.chart_ids.iter().all(|&id| id == 0));
    assert!((r.seam_metres - 1.).abs() < 1e-10);
    assert_isometry(&tube, &r);
    let mut sphere = vec![];
    for z in [P::Z, -P::Z] {
        for i in 0..4 {
            let (a, b) = (p(i * 8), p((i + 1) * 8));
            sphere.extend(if z.z > 0. { [z, a, b] } else { [z, b, a] }.map(corner));
        }
    }
    let r = unwrap(
        &sphere,
        &UnwrapOptions {
            workers: 2,
            hard_angle_deg: 180.,
            ..Default::default()
        },
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(r.chart_count >= 1 && r.seam_metres > 0.);
    assert_eq!(r.chart_ids.len(), 8);
    for t in r.uvs.chunks_exact(3) {
        assert!((t[1] - t[0]).perp_dot(t[2] - t[0]) > 0.)
    }
}
