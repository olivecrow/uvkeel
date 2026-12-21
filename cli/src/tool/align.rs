//! Apply the same mapping edits to an existing chart file in original face order.
use super::study::Study;
use super::*;
use std::collections::{BTreeSet, HashMap, HashSet};
use uv_tools::{
    mapping::{self as core_map, Align, MapMode, MapOptions, MeshInput},
    packing::GroupLayout,
    quality,
    types::RotationMode,
    validation::{self, ValidationOptions},
};

pub(super) fn requested(p: &Value) -> bool {
    [
        "align",
        "normalize_density",
        "scale",
        "flip_u",
        "flip_v",
        "rotate_deg",
        "offset_uv",
        "offset_px",
        "trim_rect",
        "stack",
        "active_edge",
        "align_u",
        "align_v",
        "snap_px",
    ]
    .iter()
    .any(|k| p.get(k).is_some())
}

fn ids(p: &Value, key: &str, index: &layout::Index) -> Result<BTreeSet<i32>> {
    let mut found = BTreeSet::new();
    for item in p[key].as_array().into_iter().flatten() {
        let id = item.as_i64().unwrap() as i32;
        if !index.lookup.contains_key(&id) || !found.insert(id) {
            return Err(bad("Unknown or repeated chart ID")
                .at(format!("params.{key}"))
                .target(json!({"chart_id":id})));
        }
    }
    Ok(found)
}

fn scope(job: &Job, c: &Charts) -> Result<(Vec<i32>, usize, usize)> {
    let p = &job.params;
    let index = layout::Index::read(c)?;
    let source = layout::group_source(job)?;
    let rules = layout::Rules::read(&source, &index, c, c.resolution_px.unwrap_or([1, 1]))?;
    let mut locked = ids(p, "pinned_charts", &index)?;
    for g in &rules.groups {
        if g.layout == GroupLayout::Pinned {
            if g.rotation != RotationMode::Fixed {
                return Err(Failure::invalid(
                    "INVALID_GROUP",
                    "Pinned groups require fixed rotation",
                ));
            }
            locked.extend(g.charts.iter().map(|&i| index.ids[i]));
        }
    }
    let chosen = if p.get("charts").is_some() {
        let selected = ids(p, "charts", &index)?;
        if !selected.is_disjoint(&locked) {
            return Err(bad("Selection includes a pinned chart").at("params.charts"));
        }
        selected
    } else {
        index
            .ids
            .iter()
            .copied()
            .filter(|id| !locked.contains(id))
            .collect()
    };
    if chosen.is_empty() {
        return Err(bad("No movable charts").at("params.charts"));
    }
    // Packing sidecars are constraints, not a request to generate a layout.
    // Only a common translation preserves an existing ordered/rigid group.
    let automatic_turn = matches!(p["align"].as_str(), Some(a) if a != "none")
        || p["flip_u"] == true
        || p["flip_v"] == true
        || matches!(p["stack"].as_str(), Some(a) if a != "none")
        || p.get("trim_rect").is_some();
    let turn = number(p, "rotate_deg", 0.);
    let translation_only = !automatic_turn
        && turn == 0.
        && p["normalize_density"] != true
        && ["scale", "align_u", "align_v", "snap_px"]
            .iter()
            .all(|k| p.get(k).is_none());
    for g in &rules.groups {
        let count = g
            .charts
            .iter()
            .filter(|&&i| chosen.contains(&index.ids[i]))
            .count();
        if count == 0 {
            continue;
        }
        if g.layout != GroupLayout::Free && (count != g.charts.len() || !translation_only) {
            return Err(Failure::invalid(
                "INVALID_GROUP",
                "Move every member of an ordered or preserved group by the same offset, or use pack",
            ));
        }
        let allowed = match g.rotation {
            RotationMode::Auto => true,
            RotationMode::Fixed => !automatic_turn && turn == 0.,
            RotationMode::Quarter => !automatic_turn && turn % 90. == 0.,
        };
        if !allowed {
            return Err(Failure::invalid(
                "INVALID_GROUP",
                "Fixed groups cannot turn. Quarter groups allow multiples of 90 degrees. Neither allows auto-orientation, flips, trim or stack.",
            ));
        }
    }
    Ok((
        c.chart_ids
            .iter()
            .map(|id| if chosen.contains(id) { *id } else { -1 })
            .collect(),
        chosen.len(),
        locked.len(),
    ))
}

pub(super) fn check_precision(corners: &[[f64; 2]], size: DVec2) -> Result<()> {
    for tri in corners.chunks_exact(3) {
        let original = std::array::from_fn::<_, 3, _>(|k| DVec2::from_array(tri[k]));
        let stored = original.map(|p| p.as_vec2().as_dvec2());
        let winding = |[a, b, c]: &[DVec2; 3]| (b - a).perp_dot(c - a);
        if (0..3).any(|i| {
            !stored[i].is_finite()
                || ((original[i] - stored[i]) * size).abs().max_element() > 1. / 32.
        }) || winding(&original).signum() != winding(&stored).signum()
            || winding(&stored) == 0.
        {
            return Err(Failure::invalid(
                "UV_PRECISION",
                "Float32 would lose more than 1/32 pixel, collapse a face or change winding",
            ));
        }
    }
    Ok(())
}

const BUDGET: usize = 90_000_000;
fn incomplete() -> Failure {
    Failure::runtime("CHECK_INCOMPLETE", "Edit audit exceeded comparison limits")
}

// A fully mirrored island can be deliberate. Mixed signs within one island,
// collapse and self-overlap cannot be explained by a whole-chart transform.
pub(super) fn audit(
    c: &Charts,
    selected: &[i32],
    copies: &[i32],
    report: &mut Report,
) -> Result<Vec<(usize, usize)>> {
    let all = study::triangles(c);
    let edited: Vec<_> = all
        .iter()
        .zip(selected)
        .filter_map(|(t, &id)| (id >= 0).then_some(*t))
        .collect();
    let q = quality::measure(&edited, None, BUDGET, &CANCEL).map_err(native)?;
    if q.incomplete {
        return Err(incomplete());
    }
    let mut mirrored = 0;
    for (&id, faces) in &q.charts {
        let flipped = q.samples[faces[0]].flipped;
        if faces.iter().any(|&i| {
            let f = &q.samples[i];
            f.collapsed || f.overlapping || f.flipped != flipped
        }) {
            return Err(Failure::invalid(
                "UV_FOLD",
                "Selected chart has a collapsed triangle, mixed winding or internal overlap",
            )
            .target(json!({"chart_id":id})));
        }
        mirrored += usize::from(flipped);
    }
    report.result["mirrored_charts"] = json!(mirrored);
    if c.space == "local" {
        return Ok(Vec::new());
    }
    // Remove only copies actually matched by StackIndex. Their representative
    // still participates in the full atlas test, including against pinned UVs.
    let copies: HashSet<_> = copies.iter().copied().collect();
    let keep: Vec<_> = (0..all.len())
        .filter(|&i| !copies.contains(&all[i].chart_id))
        .collect();
    let triangles: Vec<_> = keep.iter().map(|&i| all[i]).collect();
    let verdict = validation::validate(
        &triangles,
        &ValidationOptions {
            check_bounds: false,
            budget: BUDGET,
            max_examples: 100_000,
            ..Default::default()
        },
        None,
        &CANCEL,
    )
    .map_err(native)?;
    if verdict.incomplete || verdict.overlaps != verdict.examples.len() {
        return Err(incomplete());
    }
    let pairs: Vec<_> = verdict
        .examples
        .iter()
        .map(|pair| (keep[pair.triangle_a], keep[pair.triangle_b]))
        .collect();
    report.result["other_overlaps"] = json!(pairs.len());
    if !pairs.is_empty() {
        report.diagnostics.push(json!({"code":"UV_OVERLAP","severity":"warning","count":pairs.len(),"message":"Overlap outside matched stack copies. Check before delivery."}));
    }
    Ok(pairs)
}

pub fn run(job: &Job, dir: &Path) -> Result<Report> {
    let p = &job.params;
    if !requested(p) {
        return Err(bad("Choose an alignment or chart transform").at("params"));
    }
    let mut s = Study::load(job)?;
    let previous = s.checked_uv_revision(p)?;
    let size = s.charts.resolution_px.unwrap_or([1, 1]);
    let local = s.charts.space == "local";
    if local {
        for key in [
            "normalize_density",
            "offset_uv",
            "offset_px",
            "trim_rect",
            "snap_px",
            "align_u",
            "align_v",
        ] {
            if p.get(key).is_some() {
                return Err(bad(
                    "This setting requires normalized charts with a stored resolution",
                )
                .at(format!("params.{key}")));
            }
        }
    }
    if p.get("uv_channel").is_some() && p["uv_channel"].as_str() != s.charts.uv_channel.as_deref() {
        return Err(
            Failure::invalid("UV_CHANNEL_MISMATCH", "Channel does not match saved charts")
                .at("params.uv_channel"),
        );
    }
    let opts = mapping::edits(
        p,
        MapOptions {
            mapping: MapMode::Edit,
            width_px: size[0],
            height_px: size[1],
            ..Default::default()
        },
    )?;
    if s.mesh.is_none()
        && (opts.normalize_density
            || matches!(opts.align, Align::Rectify | Align::WorldUp)
            || p.get("source_channel").is_some())
    {
        return Err(Failure::invalid(
            "MESH_REQUIRED",
            "World up, density, quad topology and source channels require the matching mesh",
        )
        .at("inputs.mesh"));
    }
    let (selected, count, pins) = scope(job, &s.charts)?;
    mapping::check_count(p, &opts, count)?;
    let mesh = s.mesh.as_ref().map(|m| MeshInput {
        positions: &m.positions,
        indices: &m.indices,
        ..Default::default()
    });
    if let (Some(m), Some(edge)) = (mesh, opts.active_edge) {
        mapping::active_edge(m.indices, m.indices, edge, Some(&selected))?;
    }
    let original: Vec<_> = s
        .charts
        .corners
        .iter()
        .copied()
        .map(DVec2::from_array)
        .collect();
    let mut out = core_map::align_charts(
        core_map::ChartEdit {
            corners: &original,
            chart_ids: &selected,
            weld_groups: s.charts.weld_groups.as_deref(),
            mesh,
        },
        &opts,
        &CANCEL,
    )
    .map_err(native)?;
    if let Some(place) = mapping::placement(p) {
        core_map::place_charts(&mut out.uvs, &selected, dims(size), &place, &CANCEL)
            .map_err(native)?;
    }
    let before = s.charts.corners.clone();
    let mut changed = BTreeSet::new();
    let mut welds = HashMap::new();
    for (face, &id) in selected.iter().enumerate() {
        if id < 0 {
            continue;
        }
        let triple = std::array::from_fn::<_, 3, _>(|j| out.uvs[3 * face + j].to_array());
        if !local {
            check_precision(&triple, dims(size))?;
        }
        for i in 3 * face..3 * face + 3 {
            let value = out.uvs[i];
            let point = if local || value == original[i] {
                value
            } else {
                value.as_vec2().as_dvec2()
            };
            if point != original[i] {
                changed.insert(id);
                s.charts.corners[i] = point.to_array();
            }
            if let Some(groups) = &s.charts.weld_groups {
                let key = (id, groups[i], original[i].to_array().map(f64::to_bits));
                if welds.insert(key, point).is_some_and(|prior| prior != point) {
                    return Err(bad("Operation would split a welded UV vertex"));
                }
            }
        }
    }
    let mut report = Report::new(json!({
        "space":s.charts.space,"selected_charts":count,"pinned_charts":pins,"changed_charts":changed.len(),
        "triangles":selected.len(),"previous_revision":previous,"uv_revision":history::revision(&s.charts),
        "intentional_stacks":out.intentional_stacks,"recovered_quads":out.recovered_quads,
        "resolution_px":s.charts.resolution_px,"uv_channel":s.charts.uv_channel,"mesh_revision":s.revision
    }));
    let pairs = audit(&s.charts, &selected, &out.stacked_charts, &mut report)?;
    if !pairs.is_empty() {
        let revised = std::mem::replace(&mut s.charts.corners, before);
        let previous = relax::overlaps(&s.charts, BUDGET)?.ok_or_else(incomplete)?;
        s.charts.corners = revised;
        if let Some(&(a, b)) = pairs
            .iter()
            .find(|&&(a, b)| !previous.contains(&(a, b)) && !previous.contains(&(b, a)))
        {
            return Err(Failure::invalid(
                "UV_OVERLAP",
                "Alignment introduces an overlap outside a matched stack",
            )
            .target(
                json!({"triangles":[a,b],"charts":[s.charts.chart_ids[a],s.charts.chart_ids[b]]}),
            ));
        }
    }
    s.charts.write(dir, report)
}
