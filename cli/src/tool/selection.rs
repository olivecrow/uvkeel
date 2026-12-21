//! Resolve mesh and UV seeds once for both inspection and reusable selections.
use super::{study::Study, *};
use std::collections::{BTreeSet, HashMap};
use uv_tools::selection::{Element, Index, MatchBy, Options, Seeds};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Vertex,
    Edge,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    schema_version: u32,
    kind: String,
    mesh_revision: String,
    uv_revision: String,
    element: Kind,
    element_corners: Vec<usize>,
    corners: Vec<usize>,
}

fn index(s: &Study) -> Result<Index<'_>> {
    let mesh = s.mesh.as_ref().unwrap();
    let c = &s.charts;
    Index::new(
        &mesh.positions,
        &mesh.indices,
        &c.chart_ids,
        &c.corners,
        c.weld_groups.as_deref(),
        &CANCEL,
    )
    .map_err(native)
}

fn seeds(p: &Value) -> Result<Seeds> {
    if let Some(v) = p.get("vertices") {
        Vec::deserialize(v).map(Seeds::Vertices)
    } else if let Some(v) = p.get("edges") {
        Vec::deserialize(v).map(Seeds::Edges)
    } else if let Some(v) = p.get("vertex_corners") {
        Vec::deserialize(v).map(Seeds::VertexCorners)
    } else {
        Vec::deserialize(&p["edge_corners"]).map(Seeds::EdgeCorners)
    }
    .map_err(bad)
}

#[derive(Default)]
struct Group {
    elements: usize,
    cross_chart: bool,
    different_indices: bool,
}

fn describe_element(s: &Study, index: &Index, e: &Element, edge: bool, bare_obj: bool) -> Value {
    let mesh = s.mesh.as_ref().unwrap();
    let c = &s.charts;
    let vertex = |i: usize| {
        let v = mesh.indices[i];
        let mut info = json!({"vertex_id":v,"vertex_corner":index.vertex_corner(i),
            "position_m":mesh.positions[v as usize].to_array(),"uv":c.corners[i]});
        if let Some(groups) = &c.weld_groups {
            info["weld_group"] = json!(groups[i]);
        }
        if bare_obj {
            info["obj_vt"] = json!(mesh.tex_indices[i]);
        }
        info
    };
    let mut vertices = vec![vertex(e.corner)];
    if edge {
        vertices.push(vertex(3 * (e.corner / 3) + (e.corner + 1) % 3));
    }
    let incidents: Vec<_> = e.incidents.iter().map(|&i| {
        let t = i / 3;
        let mut v = json!({"triangle_id":t,"corner":i,
            "part":mesh.parts[mesh.part_ids[t] as usize],"material":mesh.materials[mesh.slots[t] as usize]});
        if edge {
            v["reversed"] = json!(index.vertex_corner(i) != index.vertex_corner(e.corner));
        }
        v
    }).collect();
    let mut item = json!({"corner":e.corner,"reference_corner":e.reference_corner,
        "chart_id":c.chart_ids[e.corner / 3],"seed":e.seed,"same_mesh":e.same_mesh,
        "vertices":vertices,"incidents":incidents});
    if edge {
        item["reversed"] = json!(e.reversed);
    }
    item
}

pub fn run(job: &Job, stage: Option<&Path>) -> Result<Report> {
    let s = Study::load(job)?;
    let p = &job.params;
    let uv_revision = s.checked_uv_revision(p)?;
    let index = index(&s)?;
    let seeds = seeds(p)?;
    let chart_id = p["chart_id"].as_i64().map(|v| v as i32);
    let by = p["match_by"].as_str().unwrap_or("position_3d");
    let match_by = match by {
        "mesh" => MatchBy::Mesh,
        "position_uv" => MatchBy::PositionUv,
        _ => MatchBy::Position3d,
    };
    let resolved = if job.op == "shared" {
        index.shared(&seeds, match_by, chart_id, &CANCEL)
    } else {
        let options = Options {
            chart_id,
            match_by,
            include_shared: p["include_shared"] == true,
        };
        index.select(&seeds, options, &CANCEL)
    };
    let selected = resolved.map_err(|e| match e {
        UvError::InvalidInput => Failure::invalid(
            "INVALID_SELECTION",
            "Missing or ambiguous seed. Check the mesh IDs or choose a chart_id, vertex_corners or edge_corners from shared.",
        ).at("params"),
        other => native(other),
    })?;

    let mut groups = HashMap::<usize, Group>::new();
    let mut chart_ids = BTreeSet::new();
    let mut seed_count = 0;
    for e in &selected.elements {
        let chart = s.charts.chart_ids[e.corner / 3];
        chart_ids.insert(chart);
        seed_count += usize::from(e.seed);
        let group = groups.entry(e.reference_corner).or_default();
        group.elements += 1;
        group.cross_chart |= chart != s.charts.chart_ids[e.reference_corner / 3];
        group.different_indices |= !e.same_mesh;
    }
    let edge = seeds.is_edge();
    let element = if edge { Kind::Edge } else { Kind::Vertex };
    let offset = integer(p, "offset", 0);
    let limit = integer(p, "limit", 128);
    let bare_obj = job.input("charts").is_none() && s.charts.source.is_none();
    let elements: Vec<_> = selected
        .elements
        .iter()
        .skip(offset)
        .take(limit)
        .map(|e| describe_element(&s, &index, e, edge, bare_obj))
        .collect();
    let end = offset + elements.len();
    let total = selected.elements.len();
    let mut report = Report::new(json!({
        "mesh_revision":s.revision, "uv_revision":uv_revision,
        "element":element, "match_by":by, "chart_ids":chart_ids,
        "seed_count":seed_count, "element_count":total, "added_count":total-seed_count,
        "vertex_count":selected.vertex_count,"corner_count":selected.corners.len(),
        "shared_groups":groups.values().filter(|g|g.elements > 1).count(),
        "cross_chart_groups":groups.values().filter(|g|g.cross_chart).count(),
        "different_index_groups":groups.values().filter(|g|g.different_indices).count(),
        "elements":elements, "next_offset":(end < total).then_some(end),
    }));
    if let Some(dir) = stage {
        let file = Saved {
            schema_version: 1,
            kind: "uv_selection".into(),
            mesh_revision: s.revision.unwrap(),
            uv_revision,
            element,
            element_corners: selected.elements.iter().map(|e| e.corner).collect(),
            corners: selected.corners,
        };
        save(dir, "selection.json", &file)?;
        report.files.push(("uv_selection", "selection.json".into()));
    }
    Ok(report)
}

/// Re-resolve the compact handles against this exact revision. Never allow a
/// stale or partial endpoint list to widen the scope of an edit.
pub(super) fn edit_mask(job: &Job, s: &Study) -> Result<Option<Vec<bool>>> {
    let path = job.input("selection");
    if (job.params["charts"] == "selection") != path.is_some() {
        return Err(
            bad("Use inputs.selection and params.charts = selection together")
                .at("inputs.selection"),
        );
    }
    let Some(path) = path else { return Ok(None) };
    let file: Saved = read_json(path, "inputs.selection")?;
    if file.schema_version != 1 || file.kind != "uv_selection" {
        return Err(bad("Expected uv_selection v1").at("inputs.selection"));
    }
    if s.revision.as_ref() != Some(&file.mesh_revision)
        || history::revision(&s.charts) != file.uv_revision
    {
        return Err(Failure::invalid(
            "STALE_SELECTION",
            "Select again on the current mesh and UV revision",
        )
        .at("inputs.selection"));
    }
    let seeds = match file.element {
        Kind::Vertex => Seeds::VertexCorners(file.element_corners),
        Kind::Edge => Seeds::EdgeCorners(file.element_corners),
    };
    let invalid = || bad("Expected complete, canonical selection corners").at("inputs.selection");
    let selected = index(s)?
        .select(&seeds, Options::default(), &CANCEL)
        .map_err(|e| {
            if e == UvError::InvalidInput {
                invalid()
            } else {
                native(e)
            }
        })?;
    let (Seeds::VertexCorners(handles) | Seeds::EdgeCorners(handles)) = seeds else {
        unreachable!()
    };
    if selected.corners != file.corners || selected.elements.iter().map(|e| e.corner).ne(handles) {
        return Err(invalid());
    }
    let mut mask = vec![false; s.charts.corners.len()];
    for i in selected.corners {
        mask[i] = true;
    }
    Ok(Some(mask))
}
