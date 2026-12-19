use glam::{DVec2, DVec3};
use std::sync::atomic::AtomicBool;
use uv_tools::{
    packing::{PackOptions, pack},
    types::{TriangleCorner, UvChart},
    unwrapping::{UnwrapOptions, unwrap},
    validation::{UvTriangle, ValidationOptions, validate},
};

fn main() -> uv_tools::error::Result<()> {
    let token = AtomicBool::new(false);
    // Each panel is a pair of triangles on its own plane.
    let mut input = Vec::new();
    let panels = [
        (110., 170.),
        (110., 170.),
        (72., 112.),
        (72., 112.),
        (146., 48.),
        (146., 48.),
        (36., 186.),
        (36., 186.),
        (64., 64.),
        (64., 64.),
        (40., 80.),
        (40., 80.),
    ];
    for (i, (width, height)) in panels.into_iter().enumerate() {
        let a = DVec3::X * width;
        let b = DVec3::Y * height;
        for position in [DVec3::ZERO, a, a + b, DVec3::ZERO, a + b, b] {
            input.push(TriangleCorner {
                position: position + DVec3::Z * (i as f64),
                index: i as i32,
                ..Default::default()
            });
        }
    }
    let mesh = unwrap(&input, &UnwrapOptions::default(), &token)?;
    let mut charts = vec![
        UvChart {
            points: vec![],
            weight: 1.0
        };
        mesh.chart_count
    ];
    for (&id, face) in mesh.chart_ids.iter().zip(mesh.uvs.chunks_exact(3)) {
        charts[id as usize].points.extend_from_slice(face);
    }
    let options = PackOptions {
        width: 512,
        height: 512,
        padding: 4,
        workers: 1,
        max_attempts: 24,
        ..Default::default()
    };
    let size = DVec2::new(options.width as f64, options.height as f64);
    let atlas = pack(&charts, &options, &token)?;
    let mut triangles = Vec::new();
    for (&id, face) in mesh.chart_ids.iter().zip(mesh.uvs.chunks_exact(3)) {
        let origin = charts[id as usize].points[0];
        let placement = atlas.placements[id as usize];
        let points = std::array::from_fn(|i| {
            let uv = placement.to_uv(face[i], origin, size);
            uv.as_vec2().as_dvec2() * size
        });
        triangles.push(UvTriangle {
            points,
            chart_id: id,
        });
    }
    let audit = validate(
        &triangles,
        &ValidationOptions {
            width: size.x,
            height: size.y,
            padding: options.padding as f64,
            ..Default::default()
        },
        None,
        &token,
    )?;
    assert!(audit.is_valid());
    println!(
        "{} charts, {} triangles, {} px padding, {:.2}% fill",
        mesh.chart_count,
        triangles.len(),
        options.padding,
        atlas.fill_percent
    );
    println!(
        "overlaps={} padding_violations={} collapsed={} outside={} incomplete={}",
        audit.overlaps, audit.padding_violations, audit.collapsed, audit.outside, audit.incomplete
    );
    if std::env::args().any(|arg| arg == "--plot") {
        for face in triangles {
            print!("{}", face.chart_id);
            for p in face.points {
                print!(" {:.4} {:.4}", p.x, p.y);
            }
            println!();
        }
    }
    Ok(())
}
