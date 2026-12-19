use super::*;
use glam::DVec3;
use std::collections::HashMap;
use uv_tools::{
    mapping::{self, MapMode, MapOptions, MeshInput},
    types::{TriangleCorner, UnwrapMode},
    unwrapping::{self, UnwrapOptions},
};

fn mode(p: &Value) -> UnwrapMode {
    match p["mode"].as_str() {
        Some("seams") => UnwrapMode::Seams,
        Some("planar") => UnwrapMode::Planar,
        Some("manual") => UnwrapMode::Manual,
        _ => UnwrapMode::Auto,
    }
}
pub fn unwrap(loaded: Loaded, p: &Value, dir: &Path) -> Result<Report> {
    let mesh = loaded.mesh;
    if mode(p) == UnwrapMode::Seams && mesh.corners.is_empty() {
        return Err(bad("Seams mode requires source UVs"));
    }
    let scale = dims(size(p, "source_resolution_px", [1, 1]));
    let options = UnwrapOptions {
        hard_angle_deg: number(p, "hard_angle_deg", 65.),
        mode: mode(p),
        workers: integer(p, "workers", 4),
        source_width: scale.x,
        source_height: scale.y,
    };
    let input: Vec<_> = mesh
        .indices
        .iter()
        .enumerate()
        .map(|(i, &vertex)| TriangleCorner {
            position: mesh.positions[vertex as usize],
            index: vertex as i32,
            slot: mesh.slots[i / 3] as i32,
            uv: mesh.corners.get(i).copied().unwrap_or_default(),
        })
        .collect();
    let out = unwrapping::unwrap(&input, &options, &CANCEL).map_err(native)?;
    let report = Report::new(
        json!({"triangles":out.chart_ids.len(),"charts":out.chart_count,"repaired":out.repaired_triangles}),
    );
    Charts::local(out.chart_ids, points(out.uvs), loaded.source).write(dir, report)
}
fn axis(p: &Value, key: &str, default: DVec3) -> DVec3 {
    p[key].as_array().map_or(default, |a| {
        DVec3::from_array(std::array::from_fn(|i| a[i].as_f64().unwrap()))
    })
}
pub fn map(loaded: Loaded, job: &Job, dir: &Path) -> Result<Report> {
    let mesh = loaded.mesh;
    let p = &job.params;
    let resolution = size(p, "resolution_px", [2048, 2048]);
    let mapping = match p["mapping"].as_str() {
        Some("plane") => MapMode::Plane,
        Some("faces") => MapMode::Faces,
        Some("box") => MapMode::Box,
        Some("cylindrical") => MapMode::Cylindrical,
        Some("spherical") => MapMode::Spherical,
        Some("strip") => MapMode::Strip,
        Some("edit") => MapMode::Edit,
        _ => MapMode::Unwrap,
    };
    let options = MapOptions {
        mapping,
        mode: mode(p),
        workers: integer(p, "workers", 4),
        hard_angle_deg: number(p, "hard_angle_deg", 65.),
        width_px: resolution[0],
        height_px: resolution[1],
        pixels_per_metre: number(p, "pixels_per_metre", 256.),
        keep_index_seams: p["keep_index_seams"] == true,
        split_materials: p["split_materials"] == true,
        use_input_uv_seams: p["use_input_uv_seams"] == true,
        align_world_up: p["align_world_up"] == true,
        u_axis: axis(p, "u_axis", DVec3::X),
        v_axis: axis(p, "v_axis", DVec3::Y),
        axis: axis(p, "axis", DVec3::Y),
        seam_direction: axis(p, "seam_direction", -DVec3::X),
        ..Default::default()
    };
    let mask = job
        .input("seams")
        .map(|path| mesh.seam_mask(path))
        .transpose()?;
    // MeshInput takes one UV per vertex. Expand only split (position, vt) pairs,
    // retaining original triangle order and converting seams before reindexing.
    let mut split = HashMap::new();
    let mut positions = Vec::new();
    let mut uv = Vec::new();
    let mut indices = Vec::new();
    let input = if mesh.corners.is_empty() {
        MeshInput {
            positions: &mesh.positions,
            indices: &mesh.indices,
            ..Default::default()
        }
    } else {
        for (i, &vertex) in mesh.indices.iter().enumerate() {
            let key = (vertex, mesh.tex_indices[i]);
            let idx = split.entry(key).or_insert_with(|| {
                positions.push(mesh.positions[vertex as usize]);
                uv.push(mesh.corners[i]);
                (positions.len() - 1) as u32
            });
            indices.push(*idx)
        }
        MeshInput {
            positions: &positions,
            indices: &indices,
            input_uv: Some(&uv),
            dest_uv: Some(&uv),
            ..Default::default()
        }
    };
    let input = MeshInput {
        slots: Some(&mesh.slots),
        seam_mask: mask.as_deref(),
        ..input
    };
    let out = mapping::map(input, &options, &CANCEL).map_err(native)?;
    let name = p["uv_channel"]
        .as_str()
        .or(loaded.channel.as_deref())
        .unwrap_or("uv0");
    let report = Report::new(
        json!({"triangles":out.chart_ids.len(),"charts":out.charts,"uv_channel":name,
        "applied_seams":out.applied_seams,"self_overlaps":out.self_overlaps}),
    );
    let mut charts = Charts::local(out.chart_ids, points(out.uvs), loaded.source);
    charts.weld_groups = Some(out.groups);
    charts.normalize(name, resolution);
    charts.write(dir, report)
}
