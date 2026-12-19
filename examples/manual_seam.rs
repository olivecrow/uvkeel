use glam::DVec3;
use std::sync::atomic::AtomicBool;
use uv_tools::mapping::{MapMode, MapOptions, MeshInput, UnwrapMode, map};

fn main() -> uv_tools::error::Result<()> {
    let positions = [DVec3::ZERO, DVec3::X, DVec3::X + DVec3::Y, DVec3::Y];
    let input = MeshInput {
        positions: &positions,
        indices: &[0, 1, 2, 0, 2, 3],
        seam_edges: &[(0, 2)],
        ..Default::default()
    };
    let options = MapOptions {
        mapping: MapMode::Unwrap,
        mode: UnwrapMode::Manual,
        width_px: 2048,
        height_px: 1024,
        pixels_per_metre: 256.,
        align_world_up: true,
        ..Default::default()
    };
    let result = map(input, &options, &AtomicBool::new(false))?;
    assert_eq!((result.applied_seams, result.charts), (1, 2));
    let pixels = result.uvs[1] * options.size();
    assert!((pixels.length() - 256.).abs() < 1e-8);
    Ok(())
}
