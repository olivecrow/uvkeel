//! Shared mesh / chart correspondence for measurement, editing and region export.
use super::{mesh::Mesh, *};
use glam::DVec3;
use std::collections::BTreeMap;
use uv_tools::{
    quality::{self, Distortion, Limits, Quality},
    validation::UvTriangle,
};

pub(super) struct Study {
    pub charts: Charts,
    pub mesh: Option<Mesh>,
    pub surface: Option<Vec<[DVec3; 3]>>,
    pub scale: DVec2,
    pub revision: Option<String>,
}
impl Study {
    pub fn load(job: &Job) -> Result<Self> {
        let p = &job.params;
        let loaded = job
            .input("mesh")
            .map(|path| Loaded::read(path, p["source_channel"].as_str()))
            .transpose()?;
        let (mesh, source, channel) = match loaded {
            Some(v) => (Some(v.mesh), v.source, v.channel),
            None => (None, None, None),
        };
        let ids: Option<Vec<i32>> = job
            .input("chart_ids")
            .map(|path| read_json(path, "inputs.chart_ids"))
            .transpose()?;
        let charts = if let Some(path) = job.input("charts") {
            let c = Charts::load(path)?;
            if (mesh.is_some() && c.source != source)
                || mesh
                    .as_ref()
                    .is_some_and(|m| m.indices.len() != c.corners.len())
                || ids.as_ref().is_some_and(|v| *v != c.chart_ids)
            {
                return Err(Failure::invalid(
                    "CHART_MISMATCH",
                    "Expected matching mesh binding, chart IDs and corner count",
                )
                .at("inputs.charts"));
            }
            if p.get("resolution_px").is_some()
                && c.resolution_px != Some(size(p, "resolution_px", [0, 0]))
            {
                return Err(
                    bad("Use the resolution stored in the charts file").at("params.resolution_px")
                );
            }
            c
        } else {
            let m = mesh
                .as_ref()
                .ok_or_else(|| bad("Provide charts or a mesh with UVs"))?;
            if m.corners.is_empty() {
                return Err(bad("Mesh has no UVs. Supply inputs.charts").at("inputs.mesh"));
            }
            let ids = match ids {
                Some(ids) => ids,
                None => m.chart_ids(source.is_some(), 0.)?,
            };
            let mut c = Charts::local(ids, points(m.corners.clone()), source);
            c.space = "normalized".into();
            c.uv_channel = channel;
            c.resolution_px = Some(size(p, "resolution_px", [1, 1]));
            if c.source.is_none() {
                c.weld_groups = Some(m.tex_indices.clone())
            }
            c.validate()?;
            c
        };
        let revision = mesh.as_ref().map(|m| handoff::model_hash(m, true));
        if p.get("mesh_revision").is_some() && p["mesh_revision"].as_str() != revision.as_deref() {
            return Err(
                Failure::invalid("STALE_MESH", "Geometry or face order changed")
                    .at("params.mesh_revision"),
            );
        }
        // Selection and alignment read indexed positions directly and need no expanded surface.
        let surface = mesh
            .as_ref()
            .filter(|_| !matches!(job.op.as_str(), "shared" | "select" | "align"))
            .map(|m| {
                m.indices
                    .chunks_exact(3)
                    .map(|t| std::array::from_fn(|i| m.positions[t[i] as usize]))
                    .collect()
            });
        let scale = charts.resolution_px.map_or(DVec2::ONE, dims);
        Ok(Self {
            charts,
            mesh,
            surface,
            scale,
            revision,
        })
    }
    pub fn checked_uv_revision(&self, p: &Value) -> Result<String> {
        let uv_revision = history::revision(&self.charts);
        if p.get("uv_revision").is_some_and(|v| v != &uv_revision) {
            return Err(
                Failure::invalid("STALE_UV", "UVs, chart IDs or welds changed")
                    .at("params.uv_revision"),
            );
        }
        Ok(uv_revision)
    }
    pub fn measure(&self, p: &Value) -> Result<Quality> {
        let q = quality::measure(
            &triangles(&self.charts),
            self.surface.as_deref(),
            integer(p, "budget", 90_000_000),
            &CANCEL,
        )
        .map_err(native)?;
        if q.incomplete {
            return Err(
                Failure::runtime("CHECK_INCOMPLETE", "Comparison budget exhausted")
                    .at("params.budget"),
            );
        }
        Ok(q)
    }
    fn example(&self, i: usize) -> Value {
        let t = &self.charts.corners[i * 3..i * 3 + 3];
        let center = t.iter().map(|&p| DVec2::from_array(p)).sum::<DVec2>() / 3.;
        let mut info =
            json!({"chart_id":self.charts.chart_ids[i],"triangle_id":i,"uv":center.to_array()});
        if let (Some(surface), Some(m)) = (&self.surface, &self.mesh) {
            info["position_m"] = json!((surface[i].iter().copied().sum::<DVec3>() / 3.).to_array());
            info["part"] = json!(m.parts[m.part_ids[i] as usize]);
            info["material"] = json!(m.materials[m.slots[i] as usize]);
        }
        info
    }
    pub fn stats(&self, q: &Quality, ids: &[usize], limits: Limits) -> Value {
        let mut area = 0.;
        let mut surface = 0.;
        let mut invalid = [0; 3];
        let mut over = 0.;
        let mut exceeded = 0;
        for &i in ids {
            let s = &q.samples[i];
            area += s.uv_area;
            surface += s.surface_m2.unwrap_or_default();
            invalid[0] += usize::from(s.flipped);
            invalid[1] += usize::from(s.collapsed);
            invalid[2] += usize::from(s.overlapping);
            if s.distortion.is_some_and(|d| d.exceeds(limits)) {
                over += s.surface_m2.unwrap();
                exceeded += 1;
            }
        }
        let mut v = json!({"triangles":ids.len(),"uv_area":area/self.scale.element_product(),
        "flipped":invalid[0],"collapsed":invalid[1],"overlapping_triangles":invalid[2]});
        if self.charts.resolution_px.is_some() {
            v["area_px2"] = json!(area)
        }
        if surface > 0. {
            v["density_unit"] = json!(if self.charts.resolution_px.is_some() {
                "px/m"
            } else {
                "local_units/m"
            });
            v["surface_m2"] = json!(surface);
            v["density"] = json!((area / surface).sqrt());
            v["over_limit_percent"] = json!(100. * over / surface);
            v["over_limit_triangles"] = json!(exceeded);
            let dist = |f: fn(Distortion) -> f64, lim: f64| {
                q.distribution(ids,f,lim).map(|d|{
            let mut stats=json!({"max":d.max,"median":d.median,"p90":d.p90,"p95":d.p95,"p99":d.p99,
                "worst":self.example(d.worst)});
            if lim.is_finite(){
                stats["limit"]=json!(lim);
                stats["over_m2"]=json!(d.over_m2);
                stats["over_percent"]=json!(d.over_percent);
            }
            stats
        })
            };
            v["axis_ratio"] = json!(dist(|d| d.axis_ratio, limits.axis));
            v["linear_distortion"] = json!(dist(Distortion::linear, limits.linear));
            v["area_distortion"] = json!(dist(Distortion::area, limits.area));
            v["stretch"] = json!(dist(|d| d.stretch, limits.linear));
            v["compression"] = json!(dist(|d| d.compression, limits.linear));
        }
        v
    }
}
pub fn triangles(c: &Charts) -> Vec<UvTriangle> {
    let scale = c.resolution_px.map_or(DVec2::ONE, dims);
    c.corners
        .chunks_exact(3)
        .zip(&c.chart_ids)
        .map(|(t, &chart_id)| UvTriangle {
            points: std::array::from_fn(|i| DVec2::from_array(t[i]) * scale),
            chart_id,
        })
        .collect()
}
pub fn limits(p: &Value) -> Limits {
    Limits {
        axis: number(p, "max_axis_ratio", 1.5),
        linear: number(p, "max_linear_distortion", f64::INFINITY),
        area: number(p, "max_area_distortion", f64::INFINITY),
    }
}
pub fn quality(job: &Job) -> Result<Report> {
    let p = &job.params;
    let study = Study::load(job)?;
    if study.mesh.is_none()
        && [
            "max_axis_ratio",
            "max_linear_distortion",
            "max_area_distortion",
            "source_channel",
        ]
        .iter()
        .any(|key| p.get(key).is_some())
    {
        return Err(bad("Surface thresholds and source channels require a mesh").at("inputs.mesh"));
    }
    let limits = limits(p);
    let q = study.measure(p)?;
    let all: Vec<_> = (0..q.samples.len()).collect();
    let summary = study.stats(&q, &all, limits);

    let mut report = Report::new(json!({"complete":true,"space":study.charts.space,
    "surface_measured":study.mesh.is_some(),"mesh_revision":study.revision,
    "resolution_px":study.charts.resolution_px,"chart_count":q.charts.len(),
    "overlaps":q.overlaps,"summary":summary}));

    let mut issues = vec![];
    let mut charts = vec![];
    let mut mirrored = 0;
    let mut mixed = 0;
    let max = integer(p, "max_examples", 16);
    for (&id, ids) in &q.charts {
        let positive = ids
            .iter()
            .any(|&i| !q.samples[i].collapsed && !q.samples[i].flipped);
        let negative = ids.iter().any(|&i| q.samples[i].flipped);
        let winding = match (positive, negative) {
            (true, true) => {
                mixed += 1;
                "mixed"
            }
            (false, true) => {
                mirrored += 1;
                "negative"
            }
            (true, false) => "positive",
            _ => "collapsed",
        };
        let failed = ids.iter().any(|&i| {
            let s = &q.samples[i];
            s.collapsed
                || s.flipped
                || s.overlapping
                || s.distortion.is_some_and(|d| d.exceeds(limits))
        });
        if failed {
            issues.push(id)
        }
        if p["detail"] == "summary" || (p["detail"] == "issues" && !failed) {
            continue;
        }
        let mut v = study.stats(&q, ids, limits);
        if failed && max > 0 {
            for (key, kind) in [
                ("flipped_example", 0),
                ("collapsed_example", 1),
                ("overlap_example", 2),
            ] {
                if let Some(&i) = ids.iter().find(|&&i| {
                    let s = &q.samples[i];
                    [s.flipped, s.collapsed, s.overlapping][kind]
                }) {
                    v[key] = study.example(i)
                }
            }
        }
        v["chart_id"] = json!(id);
        v["winding"] = json!(winding);
        if let Some(d) = summary["density"].as_f64().filter(|v| *v > 0.) {
            v["relative_density"] = json!(v["density"].as_f64().unwrap() / d);
        }
        charts.push(v)
    }
    report.result["mirrored_charts"] = json!(mirrored);
    report.result["mixed_winding_charts"] = json!(mixed);
    report.passed = Some(issues.is_empty());
    report.result["problem_charts"] = json!(issues);
    report.result["charts"] = Value::Array(charts);
    if p["detail"] != "summary"
        && let Some(m) = &study.mesh
    {
        for (name, keys, labels) in [
            ("parts", &m.part_ids, &m.parts),
            ("materials", &m.slots, &m.materials),
        ] {
            let mut grouped = BTreeMap::new();
            for (i, &key) in keys.iter().enumerate() {
                grouped.entry(key).or_insert_with(Vec::new).push(i)
            }
            let values: Vec<_> = grouped
                .into_iter()
                .map(|(k, ids)| {
                    let mut v = study.stats(&q, &ids, limits);
                    v["name"] = json!(labels[k as usize]);
                    v
                })
                .collect();
            report.result[name] = Value::Array(values);
        }
    }
    let mut examples = vec![];
    for pair in q.pairs.iter().take(max) {
        examples.push(json!({"code":"UV_OVERLAP","faces":pair.map(|i|study.example(i))}));
    }
    for (i, s) in q.samples.iter().enumerate() {
        if examples.len() >= max {
            break;
        }
        let code = if s.collapsed {
            "UV_COLLAPSED"
        } else if s.flipped {
            "UV_FLIPPED"
        } else if s.distortion.is_some_and(|d| d.exceeds(limits)) {
            "UV_DISTORTION"
        } else {
            continue;
        };
        let mut item = study.example(i);
        item["code"] = json!(code);
        if let Some(d) = s.distortion {
            item["axis_ratio"] = json!(d.axis_ratio);
            item["stretch"] = json!(d.stretch);
            item["compression"] = json!(d.compression);
            item["area_scale"] = json!(d.area_scale);
        }
        examples.push(item);
    }
    let total = q.overlaps
        + q.samples
            .iter()
            .filter(|s| s.collapsed || s.flipped || s.distortion.is_some_and(|d| d.exceeds(limits)))
            .count();
    report.result["examples_truncated"] = json!(total > examples.len());
    report.result["examples"] = Value::Array(examples);
    if !issues.is_empty() {
        report
            .diagnostics
            .push(json!({"code":"UV_QUALITY","severity":"error","charts":issues.len()}))
    }
    Ok(report)
}
