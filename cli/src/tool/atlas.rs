use super::*;
use std::collections::HashMap;
use uv_tools::{
    packing::{self, PackOptions},
    types::{RotationMode, UvChart},
    validation::{self, UvTriangle, ValidationOptions},
};

pub fn check(job: &Job) -> Result<Report> {
    let p = &job.params;
    let channel = p["uv_channel"].as_str();
    let padding = number(p, "padding_px", 0.);
    let charts = if let Some(path) = job.input("charts") {
        let c = Charts::load(path)?;
        if c.space != "normalized" {
            return Err(bad("Pack local charts before checking them").at("inputs.charts"));
        }
        if channel.is_some() && channel != c.uv_channel.as_deref() {
            return Err(
                Failure::invalid("UV_CHANNEL_MISMATCH", "Stored UV name differs")
                    .at("params.uv_channel"),
            );
        }
        c
    } else {
        let Loaded {
            mesh,
            source,
            channel,
        } = Loaded::read(job.input("mesh").unwrap(), channel)?;
        if mesh.corners.is_empty() {
            return Err(bad("No stored UV coordinates").at("inputs.mesh"));
        }
        let ids = if let Some(path) = job.input("chart_ids") {
            read_json(path, "inputs.chart_ids")?
        } else {
            mesh.chart_ids(source.is_some(), padding)?
        };
        let mut c = Charts::local(ids, points(mesh.corners), source);
        c.uv_channel = channel;
        c.space = "normalized".into();
        c.resolution_px = Some(size(p, "resolution_px", [2048, 2048]));
        c.validate()?;
        c
    };
    let stored = charts.resolution_px.unwrap();
    if size(p, "resolution_px", stored) != stored {
        return Err(bad("Resolution differs from stored metadata").at("params.resolution_px"));
    }
    let scale = dims(stored);
    let triangles: Vec<_> = charts
        .corners
        .chunks_exact(3)
        .zip(&charts.chart_ids)
        .map(|(tri, &chart_id)| UvTriangle {
            points: std::array::from_fn(|i| DVec2::from_array(tri[i]) * scale),
            chart_id,
        })
        .collect();
    let mut options = ValidationOptions {
        width: scale.x,
        height: scale.y,
        padding,
        ..Default::default()
    };
    options.budget = integer(p, "budget", options.budget);
    let audit = validation::validate(&triangles, &options, None, &CANCEL).map_err(native)?;
    if audit.incomplete {
        return Err(Failure::runtime(
            "CHECK_INCOMPLETE",
            "Comparison budget exhausted before validation finished",
        )
        .at("params.budget"));
    }
    let mut report = Report::new(
        json!({"checked_triangles":triangles.len(),"overlaps":audit.overlaps,
        "padding_violations":audit.padding_violations,"collapsed":audit.collapsed,"outside":audit.outside,"complete":true}),
    );
    report.passed = Some(audit.is_valid());
    for (code, count) in [
        ("UV_OVERLAP", audit.overlaps),
        ("UV_PADDING", audit.padding_violations),
        ("UV_COLLAPSED", audit.collapsed),
        ("UV_OUTSIDE", audit.outside),
    ] {
        if count == 0 {
            continue;
        }
        let mut item =
            json!({"code":code,"severity":"error","count":count,"target":charts.uv_channel});
        if matches!(code, "UV_OVERLAP" | "UV_PADDING")
            && let Some(pair) = audit
                .examples
                .iter()
                .find(|pair| pair.is_overlap == (code == "UV_OVERLAP"))
        {
            item["triangles"] = json!([pair.triangle_a, pair.triangle_b]);
        }
        report.diagnostics.push(item);
    }
    Ok(report)
}

pub fn pack(job: &Job, dir: &Path) -> Result<Report> {
    let p = &job.params;
    let mut input = Charts::load(job.input("charts").unwrap())?;
    let resolution = size(p, "resolution_px", [2048, 2048]);
    let source_scale = input.resolution_px.map_or(DVec2::ONE, dims);
    let mut options = PackOptions {
        width: resolution[0] as i32,
        height: resolution[1] as i32,
        ..Default::default()
    };
    options.padding = integer(p, "padding_px", options.padding as usize) as i32;
    options.workers = integer(p, "workers", options.workers);
    options.seed = p["seed"].as_i64().map_or(options.seed, |v| v as i32);
    options.max_attempts = integer(p, "max_attempts", options.max_attempts);
    options.max_seconds = number(p, "max_seconds", options.max_seconds);
    options.target_percent = number(p, "target_percent", options.target_percent);
    options.boxes_only = p["boxes_only"] == true;
    options.rotation = match p["rotation"].as_str() {
        Some("fixed") => RotationMode::Fixed,
        Some("quarter") => RotationMode::Quarter,
        _ => RotationMode::Auto,
    };
    // Group by first occurrence rather than allocating up to an arbitrary chart ID.
    let mut lookup = HashMap::new();
    let mut charts = Vec::new();
    let mut reverse = Vec::with_capacity(input.chart_ids.len());
    for (&id, tri) in input.chart_ids.iter().zip(input.corners.chunks_exact(3)) {
        let index = *lookup.entry(id).or_insert_with(|| {
            charts.push(UvChart {
                points: vec![],
                weight: 1.,
            });
            charts.len() - 1
        });
        if index >= 65536 {
            return Err(bad("Too many packing charts"));
        }
        charts[index]
            .points
            .extend(tri.iter().map(|&p| DVec2::from_array(p) * source_scale));
        reverse.push(index);
    }
    let atlas = packing::pack(&charts, &options, &CANCEL).map_err(native)?;
    for (index, tri) in reverse.into_iter().zip(input.corners.chunks_exact_mut(3)) {
        for point in tri {
            *point = atlas.placements[index]
                .to_uv(
                    DVec2::from_array(*point) * source_scale,
                    charts[index].points[0],
                    dims(resolution),
                )
                .to_array()
        }
    }
    let name = p["uv_channel"]
        .as_str()
        .or(input.uv_channel.as_deref())
        .unwrap_or("uv0")
        .to_owned();
    input.normalize(&name, resolution);
    let report = Report::new(
        json!({"triangles":input.chart_ids.len(),"charts":charts.len(),"uv_channel":name,"fill_percent":atlas.fill_percent}),
    );
    input.write(dir, report)
}
