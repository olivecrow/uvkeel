mod options;
use super::*;
use glam::DVec3;
pub(super) use options::{check_count, edits, placement};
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
    let mut options = options::projection(
        p,
        MapOptions {
            mapping,
            mode: mode(p),
            workers: integer(p, "workers", 4),
            hard_angle_deg: number(p, "hard_angle_deg", 65.),
            width_px: resolution[0],
            height_px: resolution[1],
            keep_index_seams: p["keep_index_seams"] == true,
            split_materials: p["split_materials"] == true,
            use_input_uv_seams: p["use_input_uv_seams"] == true,
            align_world_up: p["align_world_up"] == true,
            u_axis: axis(p, "u_axis", DVec3::X),
            v_axis: axis(p, "v_axis", DVec3::Y),
            axis: axis(p, "axis", DVec3::Y),
            seam_direction: axis(p, "seam_direction", -DVec3::X),
            ..Default::default()
        },
        !mesh.corners.is_empty(),
    )?;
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
    // The public edge addresses original OBJ positions. Reindex the actual
    // incident face, including split vt copies and nonsequential face order.
    if let Some(edge) = options.active_edge {
        options.active_edge = Some(active_edge(&mesh.indices, input.indices, edge, None)?);
    }
    let mut out = mapping::map(input, &options, &CANCEL).map_err(native)?;
    check_count(p, &options, out.charts)?;
    if let Some(place) = placement(p) {
        mapping::place_charts(
            &mut out.uvs,
            &out.chart_ids,
            options.size(),
            &place,
            &CANCEL,
        )
        .map_err(native)?;
    }
    let name = p["uv_channel"]
        .as_str()
        .or(loaded.channel.as_deref())
        .unwrap_or("uv0");
    let mut report = Report::new(
        json!({"triangles":out.chart_ids.len(),"charts":out.charts,"uv_channel":name,
        "applied_seams":out.applied_seams,"self_overlaps":out.self_overlaps}),
    );
    let mut charts = Charts::local(out.chart_ids, points(out.uvs), loaded.source);
    charts.weld_groups = Some(out.groups);
    let strict = super::align::requested(p)
        || ["radius", "circumference_repeats", "tile_origin", "fallback"]
            .iter()
            .any(|k| p.get(k).is_some());
    if strict {
        super::align::check_precision(&charts.corners, dims(resolution))?;
    }
    charts.normalize(name, resolution);
    if strict {
        super::align::audit(&charts, &charts.chart_ids, &out.stacked_charts, &mut report)?;
    } else if out.self_overlaps > 0 {
        report.diagnostics.push(json!({"code":"UV_INVALID","severity":"warning","message":"Inspect collapsed or overlapping charts with quality."}));
    }
    report.result["uv_revision"] = json!(history::revision(&charts));
    report.result["intentional_stacks"] = json!(out.intentional_stacks);
    report.result["recovered_quads"] = json!(out.recovered_quads);
    report.result["fallback_triangles"] = json!(out.fallback_triangles);
    report.result["strip_count"] = json!(out.strip_count);
    charts.write(dir, report)
}

pub(super) fn active_edge(
    original: &[u32],
    expanded: &[u32],
    (a, b): (u32, u32),
    selected: Option<&[i32]>,
) -> Result<(u32, u32)> {
    for (i, face) in original.chunks_exact(3).enumerate() {
        if selected.is_some_and(|ids| ids[i] < 0) {
            continue;
        }
        for j in 0..3 {
            let k = (j + 1) % 3;
            let pair = (expanded[3 * i + j], expanded[3 * i + k]);
            match (face[j], face[k]) {
                v if v == (a, b) => return Ok(pair),
                v if v == (b, a) => return Ok((pair.1, pair.0)),
                _ => {}
            }
        }
    }
    Err(Failure::invalid(
        "INVALID_ACTIVE_EDGE",
        "Expected a selected mesh edge in original position indices",
    )
    .at("params.active_edge"))
}
