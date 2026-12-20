use super::{
    layout::{Index, Rules},
    *,
};
use std::{collections::BTreeSet, time::Instant};
use uv_tools::{
    packing::{self, PackOptions, Previous, StableLayout},
    types::UvChart,
};

pub fn revision(c: &Charts) -> String {
    let mut h = blake3::Hasher::new();
    h.update(b"uv_charts/v1");
    h.update(c.space.as_bytes());
    let channel = c.uv_channel.as_deref().unwrap_or("");
    h.update(&(channel.len() as u64).to_le_bytes());
    h.update(channel.as_bytes());
    h.update(&(c.chart_ids.len() as u64).to_le_bytes());
    for v in c.resolution_px.unwrap_or_default() {
        h.update(&v.to_le_bytes());
    }
    for &id in &c.chart_ids {
        h.update(&id.to_le_bytes());
    }
    for p in &c.corners {
        for &v in p {
            h.update(&v.to_le_bytes());
        }
    }
    if let Some(groups) = &c.weld_groups {
        for g in groups {
            h.update(&g.to_le_bytes());
        }
    }
    format!("blake3:{}", h.finalize().to_hex())
}
pub fn bbox(c: &UvChart, size: [u32; 2], pad: i32) -> [i32; 4] {
    let mut lo = DVec2::INFINITY;
    let mut hi = DVec2::NEG_INFINITY;
    for &p in &c.points {
        lo = lo.min(p);
        hi = hi.max(p)
    }
    let a = (lo.floor() - DVec2::splat(pad as f64)).max(DVec2::ZERO);
    let b = (hi.ceil() + DVec2::splat(pad as f64)).min(dims(size));
    [a.x as i32, a.y as i32, b.x as i32, b.y as i32]
}
pub struct History {
    old: Index,
    reference: Index,
    dirty: BTreeSet<i32>,
    size: [u32; 2],
    prior_revision: String,
    incompatible: Option<&'static str>,
    pub mode: &'static str,
    pub reason: &'static str,
}
impl History {
    pub fn load(
        job: &Job,
        input: &Charts,
        index: &Index,
        resolution: [u32; 2],
        name: &str,
    ) -> Result<Option<Self>> {
        let p = &job.params;
        let Some(path) = job.input("previous_charts") else {
            if p.get("reuse").is_some() || p.get("changed_charts").is_some() {
                return Err(bad("Reuse requires previous_charts").at("inputs.previous_charts"));
            }
            return Ok(None);
        };
        let stored = Charts::load(path)?;
        let size = stored.resolution_px.ok_or_else(|| {
            bad("Previous charts must be normalized").at("inputs.previous_charts")
        })?;
        let prior = job
            .input("previous_reference")
            .map(Charts::load)
            .transpose()?;
        if prior.is_none() && input.space == "local" {
            return Err(
                bad("Local revisions need the pre-pack input for the previous layout")
                    .at("inputs.previous_reference"),
            );
        }
        let original = prior.as_ref().unwrap_or(&stored);
        if stored.chart_ids != original.chart_ids
            || stored.weld_groups != original.weld_groups
            || stored.source != original.source
        {
            return Err(bad(
                "Previous reference and layout must have matching face IDs, welds and source",
            )
            .at("inputs.previous_reference"));
        }
        let reference = Index::read(original)?;
        let old = Index::read(&stored)?;
        let mut dirty = BTreeSet::new();
        for id in p["changed_charts"].as_array().into_iter().flatten() {
            let id = id.as_i64().unwrap() as i32;
            if !index.lookup.contains_key(&id) || !dirty.insert(id) {
                return Err(bad("Unknown or repeated changed chart").at("params.changed_charts"));
            }
        }
        for (i, &id) in index.ids.iter().enumerate() {
            if reference
                .lookup
                .get(&id)
                .is_none_or(|&j| index.charts[i].points != reference.charts[j].points)
            {
                dirty.insert(id);
            }
        }
        let incompatible = if size != resolution {
            Some("Resolution changed")
        } else if stored.uv_channel.as_deref() != Some(name) {
            Some("UV channel changed")
        } else if input.source != original.source {
            Some("Mesh binding changed")
        } else if input.space != original.space || input.resolution_px != original.resolution_px {
            Some("Source coordinate space changed")
        } else {
            None
        };
        if input.weld_groups != original.weld_groups {
            if input.chart_ids == original.chart_ids
                && let (Some(a), Some(b)) = (&input.weld_groups, &original.weld_groups)
            {
                for (i, (u, v)) in a.iter().zip(b).enumerate() {
                    if u != v {
                        dirty.insert(input.chart_ids[i / 3]);
                    }
                }
            } else {
                dirty.extend(index.ids.iter().copied())
            }
        }
        if incompatible.is_some() {
            dirty.extend(index.ids.iter().copied())
        }
        Ok(Some(Self {
            old,
            reference,
            dirty,
            size,
            prior_revision: revision(&stored),
            incompatible,
            mode: "stable",
            reason: "previous_transforms",
        }))
    }
    fn stable(
        &self,
        index: &Index,
        rules: &Rules,
        options: &PackOptions,
        border: i32,
    ) -> std::result::Result<StableLayout, packing::LayoutError> {
        let previous: Vec<_> = index
            .ids
            .iter()
            .map(|id| {
                self.old.lookup.get(id).map(|&i| Previous {
                    reference: &self.reference.charts[i],
                    stored: &self.old.charts[i],
                    changed: self.dirty.contains(id),
                })
            })
            .collect();
        packing::reuse_layout(
            &index.charts,
            &previous,
            options,
            border,
            &rules.groups,
            &CANCEL,
        )
    }
    pub fn write(
        &self,
        index: &Index,
        charts: &Charts,
        dir: &Path,
        pad: i32,
        report: &mut Report,
    ) -> Result<()> {
        let new = Index::read(charts)?;
        let size = charts.resolution_px.unwrap();
        let ids: BTreeSet<_> = index.ids.iter().chain(&self.old.ids).copied().collect();
        let mut changes = vec![];
        let mut moved = 0;
        let mut max: f64 = 0.;
        for id in ids {
            let a = self.old.lookup.get(&id).map(|&i| &self.old.charts[i]);
            let b = new.lookup.get(&id).map(|&i| &new.charts[i]);
            let same = a.zip(b).is_some_and(|(a, b)| a.points == b.points) && self.size == size;
            if same && !self.dirty.contains(&id) {
                continue;
            }
            if !same {
                moved += 1
            }
            let delta = a
                .zip(b)
                .filter(|(a, b)| a.points.len() == b.points.len() && self.size == size)
                .map(|(a, b)| {
                    let mut peak: f64 = 0.;
                    let mut sum = 0.;
                    for (&p, &q) in a.points.iter().zip(&b.points) {
                        let d = p.distance(q);
                        sum += d;
                        peak = peak.max(d)
                    }
                    max = max.max(peak);
                    json!({"max_px":peak,"mean_px":sum/a.points.len() as f64})
                });
            changes.push(
                json!({"chart_id":id,"source_changed":self.dirty.contains(&id)||b.is_none(),
            "moved":!same,"corner_displacement":delta,
            "old_bbox_px":a.map(|c|bbox(c,self.size,0)),"new_bbox_px":b.map(|c|bbox(c,size,0)),
            "clear_px":a.map(|c|bbox(c,self.size,pad)),"rebake_px":b.map(|c|bbox(c,size,pad))}),
            );
        }
        let new_revision = revision(charts);
        let info = json!({"schema_version":1,"kind":"uv_changes","previous_revision":self.prior_revision,
        "packing_revision":new_revision,"previous_resolution_px":self.size,"resolution_px":size,
        "padding_px":pad,"mode":self.mode,"reason":self.reason,"changes":changes,
        "moved_charts":moved,"max_matched_displacement_px":max});
        save(dir, "changes.json", &info)?;
        report.files.push(("uv_changes", "changes.json".into()));
        report.result["reuse"] = json!(self.mode);
        report.result["reuse_reason"] = json!(self.reason);
        report.result["moved_charts"] = json!(moved);
        report.result["affected_charts"] = json!(changes.len());
        report.result["packing_revision"] = json!(new_revision);
        Ok(())
    }
}
pub fn solve(
    index: &Index,
    rules: &Rules,
    options: &PackOptions,
    border: i32,
    history: Option<&mut History>,
    occupancy: bool,
) -> Result<StableLayout> {
    let start = Instant::now();
    let full = |options: &PackOptions| -> Result<StableLayout> {
        let atlas = if rules.groups.is_empty() && border == options.padding {
            packing::pack(&index.charts, options, &CANCEL).map_err(native)?
        } else {
            packing::pack_constrained(&index.charts, options, border, &rules.groups, &CANCEL)
                .map_err(|e| rules.failure(e))?
        };
        let stored = index
            .charts
            .iter()
            .zip(atlas.placements)
            .map(|(c, t)| UvChart {
                points: c
                    .points
                    .iter()
                    .map(|&p| t.transform_point(p, c.points[0]))
                    .collect(),
                weight: 1.,
            })
            .collect();
        Ok(StableLayout {
            stored,
            attempts: atlas.attempts,
            fill_percent: atlas.fill_percent,
        })
    };
    let Some(h) = history else {
        return full(options);
    };
    let mut stable = None;
    if let Some(reason) = h.incompatible {
        h.reason = reason
    } else {
        let mut limited = *options;
        if occupancy {
            limited.max_seconds *= 0.25
        }
        match h.stable(index, rules, &limited, border) {
            Ok(v) => {
                if v.attempts > 0 {
                    h.reason = "relocated_in_free_space"
                }
                if !occupancy {
                    return Ok(v);
                }
                stable = Some(v)
            }
            Err(e) if e.cause == UvError::NoValidLayout => {
                h.reason = if e.detail.is_empty() {
                    "No verified stable placement"
                } else {
                    e.detail
                }
            }
            Err(e) => return Err(rules.failure(e)),
        }
    }
    if !occupancy {
        return Err(Failure::runtime("FULL_REPACK_REQUIRED", h.reason)
            .at("params.reuse")
            .target(json!({"policy":"occupancy","reason":h.reason})));
    }
    let mut remaining = *options;
    remaining.max_seconds = (remaining.max_seconds - start.elapsed().as_secs_f64()).max(0.000001);
    let candidate = full(&remaining);
    if let Some(v) = stable {
        crate::agent::check_cancel()?;
        if !candidate
            .as_ref()
            .is_ok_and(|c| c.fill_percent > v.fill_percent + 1e-7)
        {
            return Ok(v);
        }
        h.reason = "higher_verified_occupancy";
    }
    h.mode = "full";
    candidate
}
