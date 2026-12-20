//! Read-only view of the exact solver vertices, retaining the source of each lock.
use super::*;
use std::collections::BTreeMap;

#[derive(Default, Clone)]
struct Probe {
    matches: bool,
    selected: bool,
    pinned_vertex: bool,
    pinned_corner: bool,
    outside: bool,
    seam: bool,
    material: bool,
    row: Option<usize>,
}

impl Probe {
    fn reasons(
        &self,
        lock: &relax::VertexLock,
        plan: &Plan,
        id: usize,
    ) -> impl Iterator<Item = &'static str> {
        debug_assert_eq!(
            lock.pinned,
            self.pinned_vertex || self.pinned_corner || self.outside
        );
        debug_assert_eq!(lock.seam, self.seam || self.material);
        [
            (self.pinned_vertex, "pinned_vertex"),
            (self.pinned_corner, "pinned_corner"),
            (self.outside, "outside_selection"),
            (self.seam, "explicit_seam"),
            (self.material || lock.material_boundary, "material_boundary"),
            (lock.non_manifold_edge, "non_manifold_edge"),
            (
                lock.fixed_boundary && plan.options.boundary == Boundary::Fixed,
                "fixed_boundary",
            ),
            (
                lock.fixed_boundary && plan.fixed_boundaries.contains(&id),
                "fixed_boundary_chart",
            ),
        ]
        .into_iter()
        .filter_map(|(applies, name)| applies.then_some(name))
    }
}

#[derive(Serialize)]
struct Row {
    chart_id: usize,
    corner: usize,
    corners: Vec<usize>,
    vertex_ids: BTreeSet<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    weld_group: Option<u32>,
    uv: [f64; 2],
    boundary: bool,
    selected: bool,
    state: &'static str,
    reasons: Vec<&'static str>,
}

pub fn inspect(job: &Job) -> Result<Report> {
    let s = Study::load(job)?;
    let m = s.mesh.as_ref().unwrap();
    let p = &job.params;
    let uv_revision = s.checked_uv_revision(p)?;
    let mask = selection::edit_mask(job, &s)?;
    let vertices = selection(p, "vertices", m.positions.len())?;
    let corners = selection(p, "vertex_corners", m.indices.len())?;
    let filtered = !vertices.is_empty() || !corners.is_empty();
    let offset = integer(p, "offset", 0);
    let limit = integer(p, "limit", 128);
    let plan = Plan::new(job, &s, None, mask)?;
    let matches = |c: usize| vertices.contains(&(m.indices[c] as usize)) || corners.contains(&c);
    let mut charts = BTreeMap::<usize, Vec<usize>>::new();
    for (i, &id) in s.charts.chart_ids.iter().enumerate() {
        if plan.selected.contains(&(id as usize)) {
            charts.entry(id as usize).or_default().push(i);
        }
    }
    let uv = study::triangles(&s.charts);
    let mut rows = Vec::new();
    let mut counts = BTreeMap::new();
    let (mut total, mut fixed, mut soft) = (0usize, 0usize, 0usize);
    for (id, ids) in charts {
        if filtered && !ids.iter().any(|&i| (3 * i..3 * i + 3).any(matches)) {
            continue;
        }
        let (input, opts) = plan.chart(&s, &uv, id, &ids);
        let locks = relax::vertex_locks(&input, &opts, &CANCEL).map_err(native)?;
        let mut probes = vec![Probe::default(); locks.vertices.len()];
        // Filter only after collecting every constraint on the welded vertex.
        for (&t, face) in ids.iter().zip(&locks.faces) {
            let rule = plan.rules[t];
            for (k, &v) in face.iter().enumerate() {
                let c = 3 * t + k;
                let bit = 1 << k;
                let incident = bit | (1 << ((k + 2) % 3));
                let probe = &mut probes[v];
                probe.matches |= filtered && matches(c);
                probe.selected |= rule.outside_selection & bit == 0;
                probe.outside |= rule.outside_selection & bit != 0;
                probe.pinned_vertex |= rule.pinned_vertex & bit != 0;
                probe.pinned_corner |= rule.pinned_corner & bit != 0;
                probe.seam |= rule.explicit_seam & incident != 0;
                probe.material |= rule.material & incident != 0;
            }
        }
        for (probe, lock) in probes.iter_mut().zip(&locks.vertices) {
            if (filtered && !probe.matches)
                || (!filtered && !probe.selected && p["include_unselected"] != true)
            {
                continue;
            }
            let state = if lock.is_fixed() {
                fixed += 1;
                "fixed"
            } else if lock.soft {
                soft += 1;
                "soft"
            } else {
                "free"
            };
            let visible = total >= offset && rows.len() < limit;
            total += 1;
            let mut reasons = Vec::new();
            for name in probe.reasons(lock, &plan, id) {
                *counts.entry(name).or_insert(0usize) += 1;
                if visible {
                    reasons.push(name);
                }
            }
            if visible {
                debug_assert_eq!(lock.is_fixed(), !reasons.is_empty());
                probe.row = Some(rows.len());
                rows.push(Row {
                    chart_id: id,
                    corner: 0,
                    corners: Vec::new(),
                    vertex_ids: BTreeSet::new(),
                    weld_group: None,
                    uv: [0.; 2],
                    boundary: lock.boundary,
                    selected: probe.selected,
                    state,
                    reasons,
                });
            }
        }
        // Store occurrence lists only for the requested page.
        for (&t, face) in ids.iter().zip(&locks.faces) {
            for (k, &v) in face.iter().enumerate() {
                let Some(row) = probes[v].row else { continue };
                let c = 3 * t + k;
                let item = &mut rows[row];
                if item.corners.is_empty() {
                    item.corner = c;
                    item.uv = s.charts.corners[c];
                    item.weld_group = s.charts.weld_groups.as_ref().map(|g| g[c]);
                }
                item.corners.push(c);
                item.vertex_ids.insert(m.indices[c]);
            }
        }
    }
    let end = offset + rows.len();
    Ok(Report::new(json!({
        "mesh_revision":s.revision, "uv_revision":uv_revision, "space":s.charts.space,
        "vertex_count":total, "fixed_vertices":fixed, "soft_vertices":soft, "free_vertices":total-fixed-soft,
        "reason_counts":counts, "vertices":rows, "next_offset":(end < total).then_some(end)
    })))
}
