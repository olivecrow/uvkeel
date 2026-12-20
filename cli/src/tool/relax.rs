mod locks;
use super::{
    study::{self, Study},
    *,
};
pub use locks::inspect;
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};
use uv_tools::{
    quality::Quality,
    unwrapping::relax::{self, Boundary, RelaxFace, RelaxOptions},
    validation::{self, UvTriangle, ValidationOptions},
};

fn selection(p: &Value, key: &str, limit: usize) -> Result<BTreeSet<usize>> {
    let mut set = BTreeSet::new();
    for v in p[key].as_array().into_iter().flatten() {
        let i = v.as_u64().unwrap() as usize;
        if i >= limit || !set.insert(i) {
            return Err(bad("Index is repeated or out of range").at(format!("params.{key}")));
        }
    }
    Ok(set)
}
pub(super) fn overlaps(c: &Charts, budget: usize) -> Result<Option<BTreeSet<(usize, usize)>>> {
    let r = validation::validate(
        &study::triangles(c),
        &ValidationOptions {
            check_bounds: false,
            budget,
            max_examples: 100_000,
            ..Default::default()
        },
        None,
        &CANCEL,
    )
    .map_err(native)?;
    if r.incomplete {
        return Err(Failure::runtime(
            "CHECK_INCOMPLETE",
            "Overlap audit exceeded budget",
        ));
    }
    Ok((r.overlaps == r.examples.len()).then(|| {
        r.examples
            .into_iter()
            .map(|v| (v.triangle_a, v.triangle_b))
            .collect()
    }))
}

// Keep the source of each mask bit until the solver input is assembled.
#[derive(Clone, Copy, Default)]
struct FaceRules {
    pinned_vertex: u8,
    pinned_corner: u8,
    outside_selection: u8,
    soft: u8,
    explicit_seam: u8,
    material: u8,
}

struct Plan {
    selected: BTreeSet<usize>,
    fixed_boundaries: BTreeSet<usize>,
    rules: Vec<FaceRules>,
    options: RelaxOptions,
}

impl Plan {
    fn new(
        job: &Job,
        s: &Study,
        before: Option<&Quality>,
        edit_mask: Option<Vec<bool>>,
    ) -> Result<Self> {
        let p = &job.params;
        let m = s.mesh.as_ref().unwrap();
        let limits = study::limits(p);
        let auto = p["charts"] == "violations";
        let available: BTreeSet<_> = s.charts.chart_ids.iter().map(|&i| i as usize).collect();
        let selected = if let Some(mask) = &edit_mask {
            mask.chunks_exact(3)
                .zip(&s.charts.chart_ids)
                .filter_map(|(t, &id)| t.contains(&true).then_some(id as usize))
                .collect()
        } else if auto {
            let measured;
            let before = match before {
                Some(q) => q,
                None => {
                    measured = s.measure(p)?;
                    &measured
                }
            };
            before
                .charts
                .iter()
                .filter_map(|(&id, ids)| {
                    ids.iter()
                        .any(|&i| {
                            before.samples[i]
                                .distortion
                                .is_some_and(|d| d.exceeds(limits))
                        })
                        .then_some(id as usize)
                })
                .collect()
        } else if job.op == "vertex_locks" && p.get("charts").is_none() {
            // Only read-only inspection may omit the chart scope.
            available.clone()
        } else {
            selection(p, "charts", i32::MAX as usize + 1)?
        };
        let fixed_boundaries = selection(p, "fixed_boundary_charts", i32::MAX as usize + 1)?;
        if (!auto && !fixed_boundaries.is_subset(&selected))
            || !selected.is_subset(&available)
            || !fixed_boundaries.is_subset(&available)
        {
            return Err(bad("Unknown or unselected chart ID").at("params.charts"));
        }
        let pin = selection(p, "pinned_vertices", m.positions.len())?;
        let soft = selection(p, "soft_vertices", m.positions.len())?;
        let corners = selection(p, "pinned_corners", m.indices.len())?;
        if !pin.is_disjoint(&soft) {
            return Err(bad("A vertex cannot be pinned and soft").at("params.soft_vertices"));
        }
        let seams = job
            .input("seams")
            .map(|path| m.seam_mask(path))
            .transpose()?;
        let mut material = vec![0; m.slots.len()];
        if p["lock_material_boundaries"] != false && !selected.is_empty() {
            m.lock_material_edges(&mut material)?
        }
        let mut rules = vec![FaceRules::default(); m.slots.len()];
        for (i, rule) in rules.iter_mut().enumerate() {
            if i % 8192 == 0 {
                crate::agent::check_cancel()?;
            }
            rule.explicit_seam = seams.as_ref().map_or(0, |mask| mask[i]);
            rule.material = material[i];
            for k in 0..3 {
                let c = i * 3 + k;
                let v = m.indices[c] as usize;
                rule.pinned_vertex |= u8::from(pin.contains(&v)) << k;
                rule.pinned_corner |= u8::from(corners.contains(&c)) << k;
                rule.outside_selection |=
                    u8::from(edit_mask.as_ref().is_some_and(|mask| !mask[c])) << k;
                rule.soft |= u8::from(soft.contains(&v)) << k;
            }
        }
        let options = RelaxOptions {
            boundary: match p["boundary"].as_str() {
                Some("soft") => Boundary::Soft,
                Some("free") => Boundary::Free,
                _ => Boundary::Fixed,
            },
            lock_material_boundaries: p["lock_material_boundaries"] != false,
            iterations: integer(p, "iterations", 128),
            boundary_weight: number(p, "boundary_weight", 0.18),
            area_tolerance: number(p, "area_tolerance", 0.0001),
            stop_when_met: p["stop_when_met"] == true,
            preserve_direction: p["preserve_direction"] != false,
            limits,
            deadline: None,
            resolution: s.charts.resolution_px.map(dims),
        };
        Ok(Self {
            selected,
            fixed_boundaries,
            rules,
            options,
        })
    }

    fn chart(
        &self,
        s: &Study,
        uv: &[UvTriangle],
        id: usize,
        ids: &[usize],
    ) -> (Vec<RelaxFace>, RelaxOptions) {
        let m = s.mesh.as_ref().unwrap();
        let positions = s.surface.as_ref().unwrap();
        let mut options = self.options;
        if self.fixed_boundaries.contains(&id) {
            options.boundary = Boundary::Fixed;
        }
        let input = ids
            .iter()
            .map(|&i| {
                let rule = self.rules[i];
                RelaxFace {
                    positions: positions[i],
                    points: uv[i].points,
                    vertices: std::array::from_fn(|k| m.indices[3 * i + k]),
                    weld: s
                        .charts
                        .weld_groups
                        .as_ref()
                        .map(|v| std::array::from_fn(|k| v[3 * i + k])),
                    material: m.slots[i],
                    seams: rule.explicit_seam | rule.material,
                    pins: rule.pinned_vertex | rule.pinned_corner | rule.outside_selection,
                    soft: rule.soft,
                }
            })
            .collect();
        (input, options)
    }
}

pub fn run(job: &Job, dir: &Path) -> Result<Report> {
    let p = &job.params;
    let mut s = Study::load(job)?;
    let edit_mask = selection::edit_mask(job, &s)?;
    let before = s.measure(p)?;
    let plan = Plan::new(job, &s, Some(&before), edit_mask)?;
    let selected = &plan.selected;
    let limits = plan.options.limits;
    let atlas = s.charts.resolution_px.is_some() && p["independent_charts"] != true;
    let start = Instant::now();
    let deadline = p["max_seconds"]
        .as_f64()
        .map(|n| start + Duration::from_secs_f64(n));
    let mut records = vec![];
    let mut edits = vec![];
    let mut touched = Vec::new();
    let uv = study::triangles(&s.charts);
    for &id in selected {
        let ids = &before.charts[&(id as i32)];
        touched.extend_from_slice(ids);
        let mut record = json!({"chart_id":id,"before":s.stats(&before,ids,limits),"iterations":0});
        if deadline.is_some_and(|d| Instant::now() >= d) {
            record["reason"] = json!("time_limit");
            records.push(record);
            continue;
        }
        let (input, mut opts) = plan.chart(&s, &uv, id, ids);
        opts.deadline = deadline;
        let result = relax::relax_chart(&input, &opts, &CANCEL).map_err(native)?;
        record["reason"] = json!(result.reason);
        record["direction_delta_deg"] = json!(result.direction_delta_deg);
        record["iterations"] = json!(result.iterations);
        record["projection_steps"] = json!(result.projection_steps);
        record["fixed_vertices"] = json!(result.fixed_vertices);
        record["soft_vertices"] = json!(result.soft_vertices);
        if let Some(revised) = result.points {
            edits.push((id, revised))
        }
        records.push(record);
    }
    let time_limit_reached = deadline.is_some_and(|v| Instant::now() >= v);
    let budget = integer(p, "budget", 90_000_000);
    let original = if atlas && !edits.is_empty() {
        Some((s.charts.corners.clone(), overlaps(&s.charts, budget)?))
    } else {
        None
    };
    let mut changed = vec![];
    let mut changed_corners = 0;
    for (id, revised) in edits {
        for (&i, t) in before.charts[&(id as i32)].iter().zip(revised) {
            for (k, v) in t.into_iter().enumerate() {
                if v != uv[i].points[k] {
                    s.charts.corners[3 * i + k] = (v / s.scale).to_array();
                    changed_corners += 1
                }
            }
        }
        changed.push(id);
    }
    if let Some((old, prior)) = original {
        // Revert the participants in new conflicts only. A restored outline
        // may conflict with another edit, so verify the combined result again.
        let mut rejected = BTreeSet::new();
        while !changed.is_empty() {
            let Some((now, previous)) = overlaps(&s.charts, budget)?.zip(prior.as_ref()) else {
                // Too many pairs for an exact comparison. Publish no atlas edits.
                s.charts.corners = old;
                rejected.extend(changed.drain(..));
                changed_corners = 0;
                break;
            };
            let conflicts: BTreeSet<_> = now
                .difference(previous)
                .flat_map(|&(a, b)| {
                    [
                        s.charts.chart_ids[a] as usize,
                        s.charts.chart_ids[b] as usize,
                    ]
                })
                .collect();
            if conflicts.is_empty() {
                break;
            }
            let count = changed.len();
            changed.retain(|&id| {
                if !conflicts.contains(&id) {
                    return true;
                }
                rejected.insert(id);
                for &i in &before.charts[&(id as i32)] {
                    let range = 3 * i..3 * i + 3;
                    for (p, &original) in
                        s.charts.corners[range.clone()].iter_mut().zip(&old[range])
                    {
                        if *p != original {
                            changed_corners -= 1;
                            *p = original;
                        }
                    }
                }
                false
            });
            if changed.len() == count {
                return Err(Failure::runtime(
                    "CHECK_INCOMPLETE",
                    "An atlas conflict could not be isolated",
                ));
            }
        }
        for r in &mut records {
            if rejected.contains(&(r["chart_id"].as_u64().unwrap() as usize)) {
                r["reason"] = json!("atlas_overlap_guard");
                r["direction_delta_deg"] = json!(0.);
            }
        }
    }
    let after = s.measure(p)?;
    for r in &mut records {
        let ids = &before.charts[&(r["chart_id"].as_i64().unwrap() as i32)];
        r["after"] = s.stats(&after, ids, limits);
        if let Some(a) = r["before"]["uv_area"].as_f64().filter(|&v| v > 0.) {
            r["area_change_fraction"] = json!(r["after"]["uv_area"].as_f64().unwrap() / a - 1.);
        }
    }
    let comparison = json!({"mesh_revision":s.revision,"independent_charts":!atlas,"charts":records,"changed_charts":changed,"changed_corners":changed_corners,
    "before":s.stats(&before,&touched,limits),"after":s.stats(&after,&touched,limits)});
    save(dir, "relax.json", &comparison)?;
    let mut report = Report::new(
        json!({"changed_charts":changed,"changed_corners":changed_corners,"selected_charts":selected.len(),
    "before":comparison["before"],"after":comparison["after"],"time_limit_reached":time_limit_reached}),
    );
    report.files.push(("uv_relaxation", "relax.json".into()));
    s.charts.write(dir, report)
}
