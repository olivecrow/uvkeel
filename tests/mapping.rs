use glam::{DVec2 as V, DVec3 as P};
use std::{
    f64::consts::{PI, TAU},
    sync::atomic::AtomicBool,
};
use uv_tools::{error::UvError, mapping::*};

fn run(input: MeshInput<'_>, options: &MapOptions) -> Result<MapResult, UvError> {
    map(input, options, &AtomicBool::new(false))
}

const RECT: [P; 4] = [P::ZERO, P::new(2., 0., 0.), P::new(2., 1., 0.), P::Y];
const FACES: [u32; 6] = [0, 1, 2, 0, 2, 3];
const UV: [V; 4] = [V::ZERO, V::X, V::ONE, V::Y];
fn config(mapping: MapMode) -> MapOptions {
    MapOptions {
        mapping,
        width_px: 1000,
        height_px: 500,
        pixels_per_metre: 100.,
        workers: 2,
        ..Default::default()
    }
}
fn mesh<'a>(p: &'a [P], i: &'a [u32]) -> MeshInput<'a> {
    MeshInput {
        positions: p,
        indices: i,
        ..Default::default()
    }
}
fn rectangle() -> MeshInput<'static> {
    MeshInput {
        input_uv: Some(&UV),
        ..mesh(&RECT, &FACES)
    }
}
fn near(x: f64, y: f64) {
    assert!((x - y).abs() <= 0.01, "{x} != {y}")
}
fn extents(r: &MapResult, c: &MapOptions) -> (V, V) {
    let lo = r.uvs.iter().copied().reduce(V::min).unwrap() * c.size();
    let hi = r.uvs.iter().copied().reduce(V::max).unwrap() * c.size();
    (lo, hi)
}
fn arch(n: usize, closed: bool, rows: usize) -> (Vec<P>, Vec<u32>) {
    let mut p = vec![];
    let mut ix = vec![];
    let columns = if closed { n } else { n + 1 };
    for i in 0..columns {
        let a = if closed { TAU } else { PI } * i as f64 / n as f64;
        for h in 0..=rows {
            p.push(P::new(a.cos(), h as f64, -a.sin()));
        }
    }
    for i in 0..n {
        for j in 0..rows {
            let a = (i * (rows + 1) + j) as u32;
            let b = (((i + 1) % columns) * (rows + 1) + j) as u32;
            ix.extend([a, b, b + 1, a, b + 1, a + 1])
        }
    }
    (p, ix)
}
#[test]
fn manual_open_cylinder_and_duplicate_seam_requests() {
    let (p, ix) = arch(32, true, 1);
    let c = MapOptions {
        mode: UnwrapMode::Manual,
        ..config(MapMode::Unwrap)
    };
    let mut mask = vec![0; 64];
    mask[1] = 4;
    for (edges, m) in [
        (&[(0, 1)][..], None),
        (&[][..], Some(mask.as_slice())),
        (&[(1, 0)][..], Some(mask.as_slice())),
    ] {
        let input = MeshInput {
            seam_edges: edges,
            seam_mask: m,
            ..mesh(&p, &ix)
        };
        let t = Topology::new(input, &c, &AtomicBool::new(false)).unwrap();
        assert_eq!(t.seam_mask()[1], 4);
        assert_eq!(t.seam_mask()[62], 2);
        assert_ne!(t.uv_vert_id(3), t.uv_vert_id(187));
        let out = run(input, &c).unwrap();
        assert_eq!(out.charts, 1);
        assert_eq!(out.applied_seams, 1);
        assert_eq!(out.additional_seams, 0);
        assert_eq!(out.self_overlaps, 0);
        for (a, b) in [(3, 187), (5, 188)] {
            assert_ne!(out.groups[a], out.groups[b]);
            near(
                ((out.uvs[a] - out.uvs[b]) * c.size()).length(),
                6400. * (PI / 32.).sin(),
            );
        }
    }
}
#[test]
fn slit_in_closed_fan_has_no_alternate_weld() {
    let p = [P::ZERO, P::X, P::Y, -P::X, -P::Y];
    let ix = [0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 1];
    let input = MeshInput {
        seam_edges: &[(0, 1)],
        ..mesh(&p, &ix)
    };
    let c = MapOptions {
        mode: UnwrapMode::Manual,
        ..config(MapMode::Unwrap)
    };
    let r = run(input, &c).unwrap();
    assert_ne!(r.groups[0], r.groups[9]);
    assert_ne!(r.groups[1], r.groups[11]);
    assert_eq!((r.applied_seams, r.additional_seams), (1, 1));
}
#[test]
fn edit_preserves_unselected_bits_and_splits_groups() {
    let dest = [
        V::new(-0., 0.4),
        V::splat(0.1),
        V::new(-13.5, 42.),
        V::new(0.3, -0.),
    ];
    let m = MeshInput {
        dest_uv: Some(&dest),
        selected: Some(&[1, 0]),
        ..rectangle()
    };
    let c = MapOptions {
        flip_u: true,
        offset_px: V::X * 9.,
        ..config(MapMode::Edit)
    };
    let r = run(m, &c).unwrap();
    assert_eq!(r.chart_ids, [0, -1]);
    assert_ne!(r.groups[0], r.groups[3]);
    for (j, &i) in FACES.iter().enumerate().skip(3) {
        assert_eq!(
            r.uvs[j].to_array().map(f64::to_bits),
            dest[i as usize].to_array().map(f64::to_bits)
        )
    }
    near(r.uvs[0].x * 1000., 1009.);
    assert!(run(MeshInput { dest_uv: None, ..m }, &c).is_err());
}
#[test]
fn tagged_seams_material_and_nonmanifold() {
    let p = FACES.map(|i| RECT[i as usize]);
    let ix = [0, 1, 2, 3, 4, 5];
    let uv = [V::ZERO, V::X, V::ONE, V::X, V::X + V::ONE, V::ONE];
    let m = MeshInput {
        input_uv: Some(&uv),
        slots: Some(&[0, 1]),
        ..mesh(&p, &ix)
    };
    let base = config(MapMode::Unwrap);
    assert_eq!(run(m, &base).unwrap().chart_ids, [0, 0]);
    for c in [
        MapOptions {
            keep_index_seams: true,
            ..base.clone()
        },
        MapOptions {
            split_materials: true,
            ..base.clone()
        },
        MapOptions {
            mode: UnwrapMode::Seams,
            ..base.clone()
        },
    ] {
        assert_eq!(run(m, &c).unwrap().charts, 2)
    }
    let m = mesh(&RECT, &[0, 1, 2, 0, 2, 3, 0, 1, 2]);
    assert_eq!(run(m, &base).unwrap().charts, 3)
}
#[test]
fn plane_box_faces_and_world_up() {
    let c = MapOptions {
        tile_origin: P::X,
        ..config(MapMode::Plane)
    };
    let out = run(rectangle(), &c).unwrap();
    near(out.uvs[0].x * 1000., -100.);
    let c = config(MapMode::Box);
    let out = run(rectangle(), &c).unwrap();
    assert_eq!(out.chart_ids, [0, 0]);
    near(out.uvs[2].y * 500., 100.);
    let sides = [P::X, -P::X, P::Z, -P::Z, P::Y, -P::Y];
    for n in sides {
        let v = if n.y == 0. { P::Y } else { P::Z };
        let u = v.cross(n);
        let p = [P::ZERO, u, u + v, v];
        let r = run(mesh(&p, &FACES), &c).unwrap();
        assert_eq!(r.charts, 1);
        if n.y == 0. {
            near((r.uvs[2] - r.uvs[1]).y * 500., 100.)
        }
        assert_eq!(r.self_overlaps, 0)
    }
    for workers in [1, 4] {
        let c = MapOptions {
            workers,
            ..config(MapMode::Faces)
        };
        let r = run(rectangle(), &c).unwrap();
        assert_eq!(r.chart_ids, [0, 0]);
        assert_eq!(r.groups, [0, 1, 2, 0, 2, 3]);
        assert_eq!(r.additional_seams, 0);
        let mut folded = RECT;
        folded[3].z = 1e-6;
        let almost_flat = run(mesh(&folded, &FACES), &c).unwrap();
        assert_eq!(almost_flat.chart_ids, r.chart_ids);
        assert_eq!(almost_flat.groups, r.groups);
        assert_eq!(almost_flat.uvs, r.uvs);
        // Still within the normal threshold, but the upright frame changed.
        folded[3].z = 8e-5;
        assert_eq!(run(mesh(&folded, &FACES), &c).unwrap().charts, 2);
        folded[3].z = 0.1;
        assert_eq!(run(mesh(&folded, &FACES), &c).unwrap().charts, 2);
        let cut = MeshInput {
            seam_mask: Some(&[4, 0]),
            ..rectangle()
        };
        assert_eq!(run(cut, &c).unwrap().charts, 2);
    }
    let c = MapOptions {
        align_world_up: true,
        ..config(MapMode::Unwrap)
    };
    let r = run(mesh(&RECT, &[2, 0, 1, 2, 3, 0]), &c).unwrap();
    let up = (r.uvs[0] - r.uvs[2]) * c.size();
    near(up.x, 0.);
    near(up.y, 100.);
    near(((r.uvs[2] - r.uvs[1]) * c.size()).length(), 200.);
}
#[test]
fn polar_continuity_caps_density_repeats_and_poles() {
    let (mut p, mut ix) = arch(32, true, 1);
    for repeats in [0., 3.] {
        for radius in [0., 2.] {
            let c = MapOptions {
                circumference_repeats: repeats,
                radius,
                ..config(MapMode::Cylindrical)
            };
            let r = run(mesh(&p, &ix), &c).unwrap();
            assert_eq!(r.charts, 1);
            assert_eq!(r.additional_seams, 1);
            assert_eq!(r.self_overlaps, 0);
            let period = if repeats > 0. {
                3000.
            } else {
                radius.max(1.) * TAU * 100.
            };
            for t in r.uvs.chunks_exact(6) {
                near((t[1].x - t[0].x) * 1000., period / 32.);
                near((t[2].y - t[1].y) * 500., 100.);
            }
        }
    }
    p.push(P::Y);
    p.push(P::ZERO);
    for i in 0..32 {
        let j = (i + 1) % 32;
        ix.extend([64, 2 * i + 1, 2 * j + 1, 65, 2 * j, 2 * i]);
    }
    let r = run(mesh(&p, &ix), &config(MapMode::Cylindrical)).unwrap();
    assert_eq!(r.charts, 3);
    assert_eq!(r.self_overlaps, 0);
    let (mut p, _) = arch(16, true, 1);
    p.push(P::Y);
    p.push(-P::Y);
    let mut ix = vec![];
    for i in 0..16 {
        let j = (i + 1) % 16;
        ix.extend([32, 2 * i, 2 * j, 33, 2 * j, 2 * i]);
    }
    let c = config(MapMode::Spherical);
    let r = run(mesh(&p, &ix), &c).unwrap();
    assert_eq!(r.self_overlaps, 0);
    for t in r.uvs.chunks_exact(3) {
        assert!(t.iter().all(|p| p.is_finite()));
        assert!((t[1] - t[0]).perp_dot(t[2] - t[0]).abs() > 1e-9);
        near(t[0].x * 1000., (t[1].x + t[2].x) * 500.);
    }
}
#[test]
fn arch_ring_multiline_and_mixed_fallback() {
    for closed in [false, true] {
        for rows in [1, 3] {
            let (p, ix) = arch(16, closed, rows);
            let c = MapOptions {
                active_edge: Some((0, (rows + 1) as u32)),
                ..config(MapMode::Strip)
            };
            let r = run(mesh(&p, &ix), &c).unwrap();
            assert_eq!(r.recovered_quads, 16 * rows);
            assert_eq!(r.strip_count, 1);
            assert_eq!(r.self_overlaps, 0);
            assert_eq!(r.additional_seams, if closed { rows } else { 0 });
            for face in r.uvs.chunks_exact(6) {
                let a = (face[1] - face[0]) * c.size();
                let b = (face[2] - face[1]) * c.size();
                near(a.y, 0.);
                near(b.x, 0.);
                near(a.x, 200. * (if closed { PI / 16. } else { PI / 32. }).sin());
                near(b.y, 100.);
            }
        }
    }
    let (mut p, mut ix) = arch(12, true, 1);
    p.extend([P::X * 4., P::X * 5., P::X * 4. + P::Y]);
    ix.extend([24, 25, 26]);
    let m = MeshInput {
        seam_edges: &[(0, 1)],
        ..mesh(&p, &ix)
    };
    let mut c = config(MapMode::Strip);
    assert!(run(m, &c).is_err());
    for fallback in [StripFallback::Faces, StripFallback::Unwrap] {
        c.fallback = fallback;
        let r = run(m, &c).unwrap();
        assert_eq!(r.recovered_quads, 12);
        assert_eq!((r.strip_count, r.fallback_triangles), (1, 1));
        assert_eq!((r.applied_seams, r.additional_seams), (1, 0));
        assert_eq!(r.charts, 2);
        assert!(r.chart_ids.iter().all(|&id| id >= 0));
    }
}

#[test]
fn trim_fits_offsets_and_insets_in_pixels() {
    for (fit, rect, expected) in [
        (TrimFit::TileU, [0., 0.2, 1., 0.6], [0., 110., 360., 290.]),
        (TrimFit::TileV, [0.1, 0., 0.4, 1.], [110., 0., 390., 140.]),
        (TrimFit::Fit, [0.1, 0.2, 0.9, 0.6], [320., 110., 680., 290.]),
        (
            TrimFit::Stretch,
            [0.1, 0.2, 0.9, 0.6],
            [110., 110., 890., 290.],
        ),
    ] {
        let mut c = MapOptions {
            trim_rect: Some(rect),
            trim_fit: fit,
            trim_inset_px: 10.,
            trim_axis: if fit == TrimFit::TileV {
                TrimAxis::V
            } else {
                TrimAxis::U
            },
            ..config(MapMode::Edit)
        };
        let r = run(rectangle(), &c).unwrap();
        let (lo, hi) = extents(&r, &c);
        for (a, b) in [lo.x, lo.y, hi.x, hi.y].into_iter().zip(expected) {
            near(a, b)
        }
        c.offset_px = V::ONE;
        assert!(run(rectangle(), &c).is_err());
        if fit == TrimFit::TileU {
            c.offset_px = V::X * 2345.;
            assert!(run(rectangle(), &c).is_ok());
            c.trim_rect = Some([0.1, 0., 1., 1.]);
            assert_eq!(run(rectangle(), &c).unwrap_err(), UvError::TrimOutOfBounds);
        } else if fit == TrimFit::TileV {
            c.offset_px = V::Y * 2345.;
            assert!(run(rectangle(), &c).is_ok());
            c.trim_rect = Some([0., 0., 1., 0.9]);
            assert!(run(rectangle(), &c).is_err());
        }
    }
    let c = MapOptions {
        trim_rect: Some([0., 0., 1., 0.2]),
        trim_inset_px: 4.,
        trim_fit: TrimFit::TileU,
        ..config(MapMode::Box)
    };
    let (lo, hi) = extents(&run(rectangle(), &c).unwrap(), &c);
    near(lo.y, 4.);
    near(hi.y, 96.);
}
#[test]
fn stretch_trim_inset_survives_float32_export() {
    let c = MapOptions {
        width_px: 1000,
        height_px: 1000,
        trim_rect: Some([0., 0., 1., 1.]),
        trim_fit: TrimFit::Stretch,
        trim_inset_px: 2.,
        ..config(MapMode::Edit)
    };
    let r = run(rectangle(), &c).unwrap();
    for uv in r.uvs {
        let p = uv.as_vec2().as_dvec2() * c.size();
        let inset = p.min(c.size() - p);
        assert!(
            inset.min_element() >= 2. && inset.max_element() < 2.0001,
            "{inset:?}"
        );
    }
}

#[test]
fn transforms_density_bounds_and_rectify() {
    let c = MapOptions {
        scale: V::new(2., 0.5),
        rotate_deg: 90.,
        flip_u: true,
        flip_v: true,
        offset_uv: V::new(0.25, 0.5),
        offset_px: V::new(1., 2.),
        ..config(MapMode::Edit)
    };
    let r = run(rectangle(), &c).unwrap();
    near(r.uvs[0].x * 1000., 626.);
    near(r.uvs[0].y * 500., 1502.);
    near(((r.uvs[1] - r.uvs[0]) * c.size()).length(), 2000.);
    near(((r.uvs[2] - r.uvs[1]) * c.size()).length(), 250.);
    let c = MapOptions {
        normalize_density: true,
        ..config(MapMode::Edit)
    };
    let r = run(rectangle(), &c).unwrap();
    near(((r.uvs[1] - r.uvs[0]) * c.size()).length(), 200.);
    let rotated = UV.map(|p| V::from_angle(0.64).rotate(p * c.size()) / c.size());
    for align in [Align::Bounds, Align::LongestEdge, Align::Rectify] {
        let c = MapOptions {
            align,
            ..config(MapMode::Edit)
        };
        let r = run(
            MeshInput {
                input_uv: Some(&rotated),
                ..rectangle()
            },
            &c,
        )
        .unwrap();
        let (lo, hi) = extents(&r, &c);
        near((hi - lo).max_element(), 1000.);
        near((hi - lo).min_element(), 500.);
    }
    let skew = [V::ZERO, V::X, V::new(1.3, 0.95), V::new(0.1, 1.)];
    let c = MapOptions {
        align: Align::Rectify,
        ..config(MapMode::Edit)
    };
    let r = run(
        MeshInput {
            input_uv: Some(&skew),
            ..rectangle()
        },
        &c,
    )
    .unwrap();
    assert_eq!(r.recovered_quads, 1);
    near((r.uvs[0] - r.uvs[1]).y * 500., 0.);
    near((r.uvs[2] - r.uvs[1]).x * 1000., 0.);
}
#[test]
fn stack_requires_rigid_full_correspondence() {
    let p: Vec<_> = (0..3)
        .flat_map(|i| RECT.map(|p| p + P::Z * i as f64))
        .collect();
    let ix: Vec<_> = (0..3).flat_map(|i| FACES.map(|k| k + i * 4)).collect();
    for mirrored in [false, true] {
        let c = MapOptions {
            stack: if mirrored {
                Stack::Mirrored
            } else {
                Stack::Identical
            },
            ..config(MapMode::Edit)
        };
        let mut uv = UV.to_vec();
        for _ in 0..2 {
            for mut q in UV {
                if mirrored {
                    q.x = -q.x
                }
                uv.push(V::splat(2.) + V::from_angle(0.65).rotate(q * c.size()) / c.size());
            }
        }
        uv[11].y += 0.03;
        let m = MeshInput {
            input_uv: Some(&uv),
            ..mesh(&p, &ix)
        };
        let r = run(m, &c).unwrap();
        assert_eq!(r.intentional_stacks, 1);
        assert_eq!(r.uvs[..6], r.uvs[6..12]);
        assert_ne!(r.uvs[..6], r.uvs[12..]);
        assert_eq!(r.self_overlaps, 0);
        let wrong = MapOptions {
            stack: if mirrored {
                Stack::Identical
            } else {
                Stack::Mirrored
            },
            ..c
        };
        assert_eq!(run(m, &wrong).unwrap().intentional_stacks, 0)
    }
}
#[test]
fn batch_stacks_reflections_and_reversed_winding_before_offset() {
    let uv = [V::ZERO, V::X, V::new(0.25, 0.5)];
    let moved = uv.map(|p| p + V::splat(3.));
    let reflected = uv.map(|p| V::new(2. - p.x, p.y));
    let first = MeshInput {
        input_uv: Some(&uv),
        ..mesh(&RECT[..3], &[0, 1, 2])
    };
    let second = MeshInput {
        input_uv: Some(&reflected),
        ..first
    };
    let third = MeshInput {
        input_uv: Some(&moved),
        indices: &[2, 1, 0],
        ..first
    };
    let same = MeshInput {
        input_uv: Some(&moved),
        ..first
    };
    let token = AtomicBool::new(false);
    for workers in [1, 4] {
        let c = MapOptions {
            workers,
            mapping: MapMode::Edit,
            stack: Stack::Mirrored,
            offset_uv: V::new(0.5, -0.25),
            ..Default::default()
        };
        let batch = map_batch(&[first, second, third, same], &c, &token).unwrap();
        let expected = uv.map(|p| p + c.offset_uv);
        assert_eq!(batch[0].uvs, expected);
        assert_eq!(batch[1].uvs, expected);
        assert_eq!(batch[2].uvs, [expected[2], expected[1], expected[0]]);
        assert_eq!(batch[3].uvs, moved.map(|p| p + c.offset_uv));
        for (i, r) in batch.iter().enumerate() {
            assert_eq!(r.intentional_stacks, [0, 1, 1, 0][i]);
            assert_eq!(r.chart_ids, [i as i32]);
            assert_eq!(r.groups, [0, 1, 2].map(|g| g + 3 * i as u32));
            assert_eq!((r.charts, r.self_overlaps), (1, 0));
        }
        let c = MapOptions {
            stack: Stack::Identical,
            ..c
        };
        assert_eq!(
            map_batch(&[first, third], &c, &token).unwrap()[1].intentional_stacks,
            0
        );
    }
}

#[test]
fn batch_resolves_global_active_edge_only_on_its_own_mesh() {
    let token = AtomicBool::new(false);
    let inputs = [rectangle(), rectangle()];
    let mut c = MapOptions {
        active_edge: Some((5, 4)),
        ..config(MapMode::Strip)
    };
    let batch = map_batch(&inputs, &c, &token).unwrap();
    c.active_edge = Some((1, 0));
    assert_eq!(batch[1].uvs, run(rectangle(), &c).unwrap().uvs);
    c.active_edge = None;
    assert_eq!(batch[0].uvs, run(rectangle(), &c).unwrap().uvs);
    c.active_edge = Some((1, 4));
    assert_eq!(
        map_batch(&inputs, &c, &token).unwrap_err(),
        UvError::InvalidActiveEdge
    );
}

#[test]
fn identical_stacks_survive_float32_translation_and_scale_bin_boundaries() {
    let first = MeshInput {
        input_uv: Some(&[V::ZERO, V::X, V::Y]),
        ..mesh(&RECT[..3], &[0, 1, 2])
    };
    let c = MapOptions {
        mapping: MapMode::Edit,
        stack: Stack::Identical,
        ..Default::default()
    };
    let token = AtomicBool::new(false);
    for offset in [0.01, 0.1, 0.5] {
        let translated = [V::ZERO, V::X, V::Y].map(|p| (p + V::X * offset).as_vec2().as_dvec2());
        let copy = MeshInput {
            input_uv: Some(&translated),
            ..first
        };
        let r = map_batch(&[first, copy], &c, &token).unwrap();
        assert_eq!(r[1].intentional_stacks, 1);
        assert_eq!(r[0].uvs, r[1].uvs);
    }
    // Place the longest edge just to either side of ln(length) == 8.
    let side = 8f64.exp() / (2048. * 2f64.sqrt());
    let scaled = |factor| [V::ZERO, V::X, V::Y].map(|p| p * (side * factor));
    let a = scaled(1. - 1e-8);
    let b = scaled(1. + 1e-8);
    let meshes = [
        MeshInput {
            input_uv: Some(&a),
            ..first
        },
        MeshInput {
            input_uv: Some(&b),
            ..first
        },
    ];
    assert_eq!(
        map_batch(&meshes, &c, &token).unwrap()[1].intentional_stacks,
        1
    );
}

#[test]
fn repeated_scalene_charts_do_not_stack_with_the_same_winding() {
    let mut positions = Vec::new();
    let mut uv = Vec::new();
    for i in 0..2000 {
        let points = [V::ZERO, V::X, V::Y * 2.];
        positions.extend(points.map(|p| p.extend(i as f64)));
        uv.extend(points);
    }
    let indices: Vec<_> = (0..positions.len() as u32).collect();
    let input = MeshInput {
        input_uv: Some(&uv),
        ..mesh(&positions, &indices)
    };
    let c = MapOptions {
        mapping: MapMode::Edit,
        stack: Stack::Mirrored,
        workers: 1,
        ..Default::default()
    };
    let r = run(input, &c).unwrap();
    assert_eq!(
        (r.charts, r.intentional_stacks, r.self_overlaps),
        (2000, 0, 0)
    );
    assert_eq!(r.uvs, uv);
}

#[test]
fn unfolded_images_touch_after_float32_export() {
    // The first and last faces unfold on opposite sides of the same ray.
    // Their two outer images intersect microscopically in double precision.
    let p = [P::ZERO, P::X, P::Y, -P::X, -P::Y, P::new(1., 1e-12, 0.)];
    let m = mesh(&p, &[2, 0, 1, 0, 2, 3, 0, 3, 4, 0, 4, 5]);
    let r = run(
        m,
        &MapOptions {
            pixels_per_metre: 1.,
            width_px: 1,
            height_px: 1,
            ..config(MapMode::Unwrap)
        },
    )
    .unwrap();
    assert_eq!(r.charts, 1);
    let (a, b) = (r.uvs[2], r.uvs[11]);
    assert!((0.9e-12..1.1e-12).contains(&a.distance(b)));
    assert!((a - r.uvs[1]).perp_dot(b - r.uvs[1]) > 0.);
    assert_eq!(a.as_vec2(), b.as_vec2());
    assert_ne!(r.groups[2], r.groups[11]);
    assert_eq!(r.self_overlaps, 0);
}

#[test]
fn large_offset_creates_float32_overlap() {
    let uv = [
        V::ZERO,
        V::new(1., 0.33),
        V::Y,
        -V::X,
        -V::Y,
        V::new(0.5, 0.164999),
    ];
    let p = uv.map(|point| point.extend(0.));
    let m = MeshInput {
        input_uv: Some(&uv),
        ..mesh(&p, &[0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 5])
    };
    let mut c = MapOptions {
        mapping: MapMode::Edit,
        ..Default::default()
    };
    assert_eq!(run(m, &c).unwrap().self_overlaps, 0);
    c.offset_uv = V::splat(1024.);
    let r = run(m, &c).unwrap();
    assert_eq!(r.charts, 1);
    assert_eq!(r.self_overlaps, 1);
}

#[test]
fn mapping_rejects_overflowing_single_triangle() {
    let positions = [P::ZERO, P::X * 1e200, P::Y * 1e-200];
    let input = mesh(&positions, &[0, 1, 2]);
    for mode in [MapMode::Unwrap, MapMode::Faces] {
        assert_eq!(
            run(input, &config(mode)).unwrap_err(),
            UvError::DegenerateGeometry
        );
    }
}

#[test]
fn audit_detects_inside_chart_only() {
    let uv = [V::ZERO, V::X, V::ONE, V::new(0.7, 0.2)];
    let m = MeshInput {
        input_uv: Some(&uv),
        ..rectangle()
    };
    let c = config(MapMode::Edit);
    assert_eq!(run(m, &c).unwrap().self_overlaps, 1);
    let r = run(
        MeshInput {
            seam_mask: Some(&[4, 0]),
            ..m
        },
        &c,
    )
    .unwrap();
    assert_eq!(r.self_overlaps, 0);
    assert_eq!(r.charts, 2);
}
#[test]
fn concentric_rails_and_branch_partition() {
    let (mut p, ix) = arch(16, false, 1);
    for q in &mut p {
        let r = 1. + q.y * 0.4;
        *q = P::new(q.x * r, q.z * r, 0.);
    }
    let c = MapOptions {
        active_edge: Some((0, 2)),
        ..config(MapMode::Strip)
    };
    let r = run(mesh(&p, &ix), &c).unwrap();
    assert_eq!(r.strip_count, 1);
    for face in r.uvs.chunks_exact(6) {
        let u = (face[1] - face[0]) * c.size();
        let v = (face[2] - face[1]) * c.size();
        near(u.x, 240. * (PI / 32.).sin());
        near(u.y, 0.);
        near(v.x, 0.);
        near(v.y.abs(), 40.);
    }
    let p: Vec<_> = (0..12)
        .map(|i| P::new((i % 4) as f64, (i / 4) as f64, 0.))
        .collect();
    let ix: Vec<_> = [0, 1, 2, 5]
        .into_iter()
        .flat_map(|i| [i, i + 1, i + 5, i, i + 5, i + 4])
        .collect();
    let c = MapOptions {
        active_edge: Some((0, 1)),
        ..config(MapMode::Strip)
    };
    let r = run(mesh(&p, &ix), &c).unwrap();
    assert_eq!((r.recovered_quads, r.strip_count), (4, 2));
    assert_eq!(r.chart_ids, [0, 0, 0, 0, 0, 0, 1, 1]);
    assert_eq!(r.self_overlaps, 0);
}
#[test]
fn inclined_faces_follow_neighbor_and_rotated_frame() {
    let p = [
        -P::X,
        -P::X + P::Y,
        P::ZERO,
        P::Y,
        P::X - P::Z,
        P::X - P::Z + P::Y,
    ];
    let ix = [0, 2, 3, 0, 3, 1, 2, 4, 5, 2, 5, 3];
    for (u, v) in [(P::X, P::Y), (P::Z, P::X)] {
        let points = p.map(|q| u * q.x + v * q.y + u.cross(v) * q.z);
        let c = MapOptions {
            u_axis: u,
            v_axis: v,
            ..config(MapMode::Box)
        };
        let r = run(mesh(&points, &ix), &c).unwrap();
        assert_eq!(r.charts, 1);
        near((r.uvs[8] - r.uvs[7]).y * 500., 100.);
        near((r.uvs[7] - r.uvs[6]).x * 1000., 100.);
    }
}
#[test]
fn non_axial_meridian_and_parallel_replay() {
    let (p, ix) = arch(1024, true, 3);
    let c = MapOptions {
        seam_direction: P::new(0.83, 0., -0.55),
        workers: 1,
        ..config(MapMode::Cylindrical)
    };
    let a = run(mesh(&p, &ix), &c).unwrap();
    let b = run(
        mesh(&p, &ix),
        &MapOptions {
            workers: 4,
            ..c.clone()
        },
    )
    .unwrap();
    assert_eq!(a.uvs, b.uvs);
    assert_eq!(a.groups, b.groups);
    assert_eq!(a.self_overlaps, 0);
    for t in a.uvs.chunks_exact(6) {
        near((t[1] - t[0]).x * 1000., TAU * 100. / 1024.);
        near((t[4] - t[5]).x * 1000., TAU * 100. / 1024.);
    }
}

#[test]
fn reusable_topology_and_cancellation() {
    let m = MeshInput {
        seam_edges: &[(0, 2)],
        ..rectangle()
    };
    let c = MapOptions {
        mode: UnwrapMode::Manual,
        ..config(MapMode::Unwrap)
    };
    let topo = Topology::new(m, &c, &AtomicBool::new(false)).unwrap();

    let raw = map_topology(&topo, &c, &AtomicBool::new(false)).unwrap();
    let full = run(m, &c).unwrap();
    assert_eq!(raw.uvs, full.uvs);
    assert_eq!(raw.groups, full.groups);
    assert_eq!(raw.applied_seams, 1);
    assert_eq!(raw.charts, 2);
    assert_eq!(
        map(m, &c, &AtomicBool::new(true)).unwrap_err(),
        UvError::Cancelled
    );
}

#[test]
fn closed_ring_cut_and_welded_split_normal_edges() {
    let (p, ix) = arch(16, true, 2);
    let edges: Vec<_> = (0..16)
        .map(|i| (3 * i + 1, 3 * ((i + 1) % 16) + 1))
        .collect();
    let mask: Vec<u8> = (0..16).flat_map(|_| [0, 2, 0, 0]).collect();
    let c = MapOptions {
        mode: UnwrapMode::Manual,
        ..config(MapMode::Unwrap)
    };
    for (seam_edges, seam_mask) in [(edges.as_slice(), None), (&[][..], Some(mask.as_slice()))] {
        let m = MeshInput {
            seam_edges,
            seam_mask,
            ..mesh(&p, &ix)
        };
        let t = Topology::new(m, &c, &AtomicBool::new(false)).unwrap();
        let out = map_topology(&t, &c, &AtomicBool::new(false)).unwrap();
        assert_eq!(
            (out.applied_seams, out.charts, out.self_overlaps),
            (16, 2, 0)
        );
        for i in 0..16 {
            let e = i * 12;
            assert_ne!(out.chart_ids[i * 4], out.chart_ids[i * 4 + 2]);
            for (a, b) in [(e + 4, e + 7), (e + 5, e + 6)] {
                assert_ne!(t.uv_vert_id(a), t.uv_vert_id(b));
                assert_ne!(out.groups[a], out.groups[b]);
            }
        }
    }
    // Neither half-edge uses the exact endpoint pair (0, 4).
    let expanded = FACES.map(|i| RECT[i as usize]);
    let r = run(
        MeshInput {
            seam_edges: &[(0, 4)],
            ..mesh(&expanded, &[0, 1, 2, 3, 4, 5])
        },
        &c,
    )
    .unwrap();
    assert_eq!((r.charts, r.applied_seams, r.additional_seams), (2, 1, 0));
    assert_eq!(r.seam_metres, 5f64.sqrt());
}

#[test]
fn manual_ignores_hard_angle_and_planar_splits_a_fold() {
    let points = [P::ZERO, P::X, P::Y, P::Z];
    let m = mesh(&points, &[0, 1, 2, 1, 0, 3]);
    for (mode, charts) in [
        (UnwrapMode::Auto, 2),
        (UnwrapMode::Planar, 2),
        (UnwrapMode::Manual, 1),
    ] {
        let options = MapOptions {
            mode,
            hard_angle_deg: 1.,
            ..config(MapMode::Unwrap)
        };
        let out = run(m, &options).unwrap();
        assert_eq!(out.charts, charts);
        assert_eq!(out.additional_seams, charts - 1);
        assert_eq!(out.self_overlaps, 0);
        for p in out.uvs.chunks_exact(3) {
            let u = (p[1] - p[0]) * options.size();
            let v = (p[2] - p[0]) * options.size();
            assert!((u.perp_dot(v) - 10000.).abs() < 1e-9);
        }
    }
    let seams = MapOptions {
        mode: UnwrapMode::Seams,
        ..config(MapMode::Unwrap)
    };
    assert_eq!(run(m, &seams).unwrap_err(), UvError::InvalidInput);
}

#[test]
fn selection_precedes_manifold_and_degeneracy_tests() {
    let ix = [0, 1, 2, 0, 2, 3, 0, 1, 2, 0, 0, 0];
    let m = MeshInput {
        selected: Some(&[1, 1, 0, 0]),
        dest_uv: Some(&UV),
        ..mesh(&RECT, &ix)
    };
    for mode in [UnwrapMode::Manual, UnwrapMode::Planar, UnwrapMode::Auto] {
        let c = MapOptions {
            mode,
            ..config(MapMode::Unwrap)
        };
        let r = run(m, &c).unwrap();
        assert_eq!(r.chart_ids, [0, 0, -1, -1]);
        assert_eq!(
            r.uvs[6..],
            [V::ZERO, V::X, V::ONE, V::ZERO, V::ZERO, V::ZERO]
        );
        assert_eq!(r.groups[6], r.groups[9]);
        assert_ne!(r.groups[6], r.groups[0]);
        assert_eq!((r.self_overlaps, r.repaired_triangles), (0, 0));
    }
    let none = MeshInput {
        selected: Some(&[0; 4]),
        ..m
    };
    assert_eq!(
        run(none, &config(MapMode::Unwrap)).unwrap().chart_ids,
        [-1; 4]
    );
}

#[test]
fn straight_strip_l_junction_and_seed_direction() {
    let p: Vec<_> = (0..9)
        .map(|i| P::new((i % 3) as f64, (i / 3) as f64, 0.))
        .collect();
    let ix: Vec<_> = [0, 1, 3]
        .into_iter()
        .flat_map(|i| [i, i + 1, i + 4, i, i + 4, i + 3])
        .collect();
    let mut c = MapOptions {
        active_edge: Some((1, 0)),
        ..config(MapMode::Strip)
    };
    for (indices, strips) in [(&ix[..12], 1), (&ix[..], 2)] {
        let r = run(mesh(&p, indices), &c).unwrap();
        assert_eq!(r.strip_count, strips);
        near((r.uvs[0] - r.uvs[1]).x * 1000., 100.);
        for q in r.uvs.chunks_exact(6) {
            near((q[1] - q[0]).y * 500., 0.);
            near((q[2] - q[1]).x * 1000., 0.);
        }
    }
    for edge in [(0, 4), (2, 8), (0, 0), (0, u32::MAX)] {
        c.active_edge = Some(edge);
        assert_eq!(
            run(mesh(&p, &ix), &c).unwrap_err(),
            UvError::InvalidActiveEdge
        );
    }
}

#[test]
fn edit_uses_source_boundaries_and_world_height_gradient() {
    let p = FACES.map(|i| RECT[i as usize]);
    let mut uv = FACES.map(|i| UV[i as usize]);
    let ix = [0, 1, 2, 3, 4, 5];
    let c = config(MapMode::Edit);
    let input = |uv| MeshInput {
        slots: Some(&[0, 1]),
        input_uv: Some(uv),
        ..mesh(&p, &ix)
    };
    for (index, material, charts) in [(false, false, 1), (true, false, 2), (false, true, 2)] {
        let opts = MapOptions {
            keep_index_seams: index,
            split_materials: material,
            ..c.clone()
        };
        assert_eq!(run(input(&uv), &opts).unwrap().charts, charts);
    }
    uv[3].x += 0.1;
    assert_eq!(
        run(
            MeshInput {
                input_uv: Some(&uv),
                ..mesh(&p, &ix)
            },
            &c
        )
        .unwrap()
        .charts,
        2
    );
    let rotated = UV.map(|p| V::from_angle(1.27).rotate(p * c.size()) / c.size());
    let options = MapOptions {
        align: Align::WorldUp,
        normalize_density: true,
        ..c
    };
    let r = run(
        MeshInput {
            input_uv: Some(&rotated),
            ..rectangle()
        },
        &options,
    )
    .unwrap();
    let dy = (r.uvs[2] - r.uvs[1]) * options.size();
    near(dy.x, 0.);
    near(dy.y, 100.);
    let flat = [V::ONE; 4];
    assert_eq!(
        run(
            MeshInput {
                input_uv: Some(&flat),
                ..rectangle()
            },
            &config(MapMode::Edit)
        )
        .unwrap()
        .self_overlaps,
        1
    );
}

#[test]
fn polar_branch_tracks_requested_meridian_and_exact_repeat() {
    let (p, ix) = arch(32, true, 1);
    for mode in [MapMode::Cylindrical, MapMode::Spherical] {
        let c = MapOptions {
            seam_direction: P::X,
            circumference_repeats: 2.5,
            ..config(mode)
        };
        let r = run(mesh(&p, &ix), &c).unwrap();
        assert_eq!(r.additional_seams, 1);
        near(r.uvs[0].x * 1000., 0.);
        near(r.uvs[31 * 6 + 1].x * 1000., 2500.);
        for q in r.uvs.chunks_exact(6) {
            near((q[1] - q[0]).x * 1000., 2500. / 32.);
        }
    }
}

#[test]
fn mapping_output_feeds_the_existing_packer_in_pixel_units() {
    use uv_tools::{
        packing::{PackOptions, pack},
        types::UvChart,
    };
    let c = MapOptions {
        mode: UnwrapMode::Manual,
        ..config(MapMode::Unwrap)
    };
    let input = MeshInput {
        seam_edges: &[(0, 2)],
        ..rectangle()
    };
    let r = run(input, &c).unwrap();
    let mut charts = vec![
        UvChart {
            points: vec![],
            weight: 1.
        };
        r.charts
    ];
    for (&id, corners) in r.chart_ids.iter().zip(r.uvs.chunks_exact(3)) {
        charts[id as usize]
            .points
            .extend(corners.iter().map(|&uv| uv * c.size()));
    }
    let options = PackOptions {
        max_attempts: 32,
        workers: 1,
        ..Default::default()
    };
    let packed = pack(&charts, &options, &AtomicBool::new(false)).unwrap();
    assert_eq!(packed.placements.len(), 2);
    assert!(packed.scale_px_per_unit > 0.);
}

#[test]
fn vertex_limit_is_independent_of_corner_count() {
    assert_eq!(MAX_VERTICES, 3_000_000);
    let mut positions = vec![P::ZERO; MAX_VERTICES + 1];
    positions[1] = P::X;
    positions[MAX_VERTICES - 1] = P::Y;
    let indices = [0, 1, (MAX_VERTICES - 1) as u32];
    let c = config(MapMode::Plane);
    assert_eq!(
        run(mesh(&positions, &indices), &c).unwrap_err(),
        UvError::InvalidInput
    );
    let r = run(mesh(&positions[..MAX_VERTICES], &indices), &c).unwrap();
    assert_eq!((r.charts, r.self_overlaps), (1, 0));
}

#[test]
fn reuse_rejects_stale_cuts_and_accepts_new_projections() {
    let token = AtomicBool::new(false);
    let opts = config(MapMode::Plane);
    let topology = Topology::new(rectangle(), &opts, &token).unwrap();
    let changed = MapOptions {
        mapping: MapMode::Box,
        rotate_deg: 30.,
        workers: 1,
        ..opts.clone()
    };
    let result = map_topology(&topology, &changed, &token).unwrap();
    assert_eq!(result.uvs, run(rectangle(), &changed).unwrap().uvs);
    assert_eq!(result.topology_ms, 0.);
    let stale = MapOptions {
        keep_index_seams: true,
        ..changed
    };
    assert_eq!(
        map_topology(&topology, &stale, &token).unwrap_err(),
        UvError::InvalidInput
    );
}

#[test]
fn rectify_preserves_quad_centroid_and_mean_rail_length() {
    let uv = [
        V::new(0.1, 0.2),
        V::new(0.8, 0.3),
        V::new(0.9, 1.1),
        V::new(0.2, 0.9),
    ];
    let c = MapOptions {
        align: Align::Rectify,
        active_edge: Some((0, 1)),
        ..config(MapMode::Edit)
    };
    let r = run(
        MeshInput {
            input_uv: Some(&uv),
            ..rectangle()
        },
        &c,
    )
    .unwrap();
    let before = uv.map(|p| p * c.size());
    let after = [0, 1, 2, 5].map(|i| r.uvs[i] * c.size());
    assert!((before.iter().sum::<V>() - after.iter().sum::<V>()).length() < 1e-8);
    near(
        after[1].x - after[0].x,
        (before[0].distance(before[1]) + before[2].distance(before[3])) * 0.5,
    );
    near(
        after[2].y - after[1].y,
        (before[0].distance(before[3]) + before[1].distance(before[2])) * 0.5,
    );
}
