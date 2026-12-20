//! Thin adapters. Geometry, packing and validation remain in uv_tools.
mod align;
mod atlas;
mod handoff;
mod history;
mod layout;
mod mapping;
mod mesh;
mod overlay;
mod regions;
mod relax;
mod schema;
mod selection;
mod study;
pub use schema::{describe, spec};

use crate::agent::{CANCEL, Failure, Job, Report, Result};
use glam::DVec2;
use handoff::{Binding, Loaded, valid_id};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{fs, path::Path};
use uv_tools::{
    MAX_TRIANGLES,
    error::{UvError, UvStatus},
};

pub const NAME: &str = "uvkeel";
pub const OPS: &[&str] = &[
    "unwrap",
    "map",
    "pack",
    "check",
    "quality",
    "relax",
    "regions",
    "shared",
    "select",
    "vertex_locks",
    "overlay",
    "align",
];

fn bad(message: impl ToString) -> Failure {
    Failure::invalid("INVALID_INPUT", message)
}
fn native(e: UvError) -> Failure {
    use UvError::*;
    let fault = match e {
        InvalidInput => bad(e),
        Cancelled => Failure::runtime("CANCELLED", e),
        NoValidLayout => Failure::runtime("NO_VALID_LAYOUT", e),
        DegenerateGeometry => Failure::invalid("DEGENERATE_GEOMETRY", e),
        WorkerSetupFailed => Failure::runtime("WORKER_SETUP_FAILED", e),
        StripRejected => Failure::invalid("STRIP_REJECTED", e),
        InvalidActiveEdge => Failure::invalid("INVALID_ACTIVE_EDGE", e),
        TrimOutOfBounds => Failure::invalid("TRIM_OUT_OF_BOUNDS", e),
    };
    fault.native(UvStatus::from(e) as i32)
}
fn read_json<T: DeserializeOwned>(path: &Path, role: &str) -> Result<T> {
    serde_json::from_slice(&fs::read(path)?).map_err(|e| bad(e).at(role))
}
fn integer(p: &Value, key: &str, default: usize) -> usize {
    p[key].as_u64().map_or(default, |n| n as usize)
}
fn number(p: &Value, key: &str, default: f64) -> f64 {
    p[key].as_f64().unwrap_or(default)
}
fn size(p: &Value, key: &str, default: [u32; 2]) -> [u32; 2] {
    p[key].as_array().map_or(default, |a| {
        [a[0].as_u64().unwrap() as u32, a[1].as_u64().unwrap() as u32]
    })
}
fn dims([w, h]: [u32; 2]) -> DVec2 {
    DVec2::new(w as f64, h as f64)
}
fn points(v: Vec<DVec2>) -> Vec<[f64; 2]> {
    v.into_iter().map(|p| p.to_array()).collect()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Charts {
    schema_version: u32,
    kind: String,
    space: String,
    chart_ids: Vec<i32>,
    corners: Vec<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    uv_channel: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resolution_px: Option<[u32; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    weld_groups: Option<Vec<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<Binding>,
}
impl Charts {
    fn local(chart_ids: Vec<i32>, corners: Vec<[f64; 2]>, source: Option<Binding>) -> Self {
        Self {
            schema_version: 1,
            kind: "uv_charts".into(),
            space: "local".into(),
            chart_ids,
            corners,
            source,
            uv_channel: None,
            resolution_px: None,
            weld_groups: None,
        }
    }
    fn validate(&self) -> Result<()> {
        let n = self.chart_ids.len();
        if self.schema_version != 1
            || self.kind != "uv_charts"
            || !(1..=MAX_TRIANGLES).contains(&n)
            || self.corners.len() != 3 * n
            || self.chart_ids.iter().any(|&id| id < 0)
            || self.weld_groups.as_ref().is_some_and(|g| g.len() != 3 * n)
            || self.corners.iter().flatten().any(|v| !v.is_finite())
        {
            return Err(bad(
                "Expected three finite UV pairs per triangle and nonnegative chart IDs",
            ));
        }
        match self.space.as_str() {
            "normalized"
                if self.resolution_px.is_some_and(|s| !s.contains(&0))
                    && self.uv_channel.as_deref().is_some_and(valid_id) =>
            {
                Ok(())
            }
            "local" if self.resolution_px.is_none() && self.uv_channel.is_none() => Ok(()),
            _ => Err(bad(
                "Normalized charts require a named channel and resolution. Local charts carry neither.",
            )),
        }
    }
    fn load(path: &Path) -> Result<Self> {
        let mut charts: Self = read_json(path, "inputs.charts")?;
        charts.validate()?;
        if let Some(source) = &mut charts.source {
            source.restore(path.parent().unwrap(), charts.corners.len())?
        }
        Ok(charts)
    }
    fn normalize(&mut self, channel: &str, resolution: [u32; 2]) {
        self.space = "normalized".into();
        self.resolution_px = Some(resolution);
        self.uv_channel = Some(channel.into());
        for p in &mut self.corners {
            *p = DVec2::from_array(*p).as_vec2().as_dvec2().to_array()
        }
    }
    fn write(mut self, dir: &Path, mut report: Report) -> Result<Report> {
        self.validate()?;
        if let Some(source) = &mut self.source {
            if let Some(channel) = &self.uv_channel {
                let attachment = source.attachment(channel, &self.corners)?;
                save(dir, "uv_attachment.json", &attachment)?;
                report
                    .files
                    .insert(0, ("uv_attachment", "uv_attachment.json".into()));
            }
            source.relocate(dir)?;
        }
        save(dir, "charts.json", &self)?;
        report.files.insert(0, ("uv_charts", "charts.json".into()));
        Ok(report)
    }
}
fn save(dir: &Path, name: &str, value: &impl Serialize) -> Result<()> {
    let data = serde_json::to_vec(value).map_err(|e| Failure::runtime("INVALID_OUTPUT", e))?;
    fs::write(dir.join(name), data)?;
    Ok(())
}

pub fn execute(job: &Job, stage: Option<&Path>) -> Result<Report> {
    let p = &job.params;
    for k in ["source_channel", "uv_channel"] {
        if p[k].as_str().is_some_and(|s| !valid_id(s)) {
            return Err(bad("Expected a named UV channel").at(format!("params.{k}")));
        }
    }
    match job.op.as_str() {
        "shared" | "select" => selection::run(job, stage),
        "regions" => regions::run(job, stage.unwrap()),
        "quality" => study::quality(job),
        "relax" => relax::run(job, stage.unwrap()),
        "vertex_locks" => relax::inspect(job),
        "align" => align::run(job, stage.unwrap()),
        "overlay" => overlay::run(job, stage.unwrap()),
        "check" => atlas::check(job),
        "pack" => atlas::pack(job, stage.unwrap()),
        "map" | "unwrap" => {
            let loaded = Loaded::read(job.input("mesh").unwrap(), p["source_channel"].as_str())?;
            if job.op == "unwrap" {
                mapping::unwrap(loaded, p, stage.unwrap())
            } else {
                mapping::map(loaded, job, stage.unwrap())
            }
        }
        _ => unreachable!(),
    }
}
