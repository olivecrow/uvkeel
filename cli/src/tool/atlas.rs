use super::layout::{Index, Rules, rotation};
use super::*;
use uv_tools::{
    packing::PackOptions,
    types::RotationMode,
    validation::{self, ValidationOptions},
};

pub(super) fn read_atlas(job: &Job, default_size: [u32; 2], padding: f64) -> Result<Charts> {
    let p = &job.params;
    let channel = p["uv_channel"].as_str();
    let charts = if let Some(path) = job.input("charts") {
        let c = Charts::load(path)?;
        if c.space != "normalized" {
            return Err(bad("Expected normalized charts with stored UVs").at("inputs.charts"));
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
        c.resolution_px = Some(size(p, "resolution_px", default_size));
        if c.source.is_none() {
            c.weld_groups = Some(mesh.tex_indices);
        }
        c.validate().map_err(|e| e.at("inputs.chart_ids"))?;
        c
    };
    Ok(charts)
}

pub fn check(job: &Job) -> Result<Report> {
    let p = &job.params;
    let padding = number(p, "padding_px", 0.);
    let border = number(p, "border_px", padding);
    let reference = job.input("reference_charts");
    if reference.is_none() && (p.get("groups").is_some() || p.get("rotation").is_some()) {
        return Err(
            Failure::invalid("MISSING_FIELD", "Layout checks require the original charts")
                .at("inputs.reference_charts"),
        );
    }
    let charts = read_atlas(job, [2048, 2048], padding)?;
    let stored = charts.resolution_px.unwrap();
    if size(p, "resolution_px", stored) != stored {
        return Err(bad("Resolution differs from stored metadata").at("params.resolution_px"));
    }
    let scale = dims(stored);
    let triangles = study::triangles(&charts);
    let mut options = ValidationOptions {
        width: scale.x,
        height: scale.y,
        padding,
        ..Default::default()
    };
    options.budget = integer(p, "budget", options.budget);
    let audit = validation::validate_with_border(&triangles, &options, border, None, &CANCEL)
        .map_err(native)?;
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
    if let Some(path) = reference {
        if padding.fract() != 0.
            || border.fract() != 0.
            || stored.iter().any(|v| !(32..=32768).contains(v))
        {
            return Err(
                bad("Layout checks require integer margins and a packing resolution").at("params"),
            );
        }
        let original = Charts::load(path)?;
        if original.source != charts.source || original.weld_groups != charts.weld_groups {
            return Err(Failure::invalid(
                "CHART_MISMATCH",
                "The source binding or weld groups differ",
            )
            .at("inputs.reference_charts"));
        }
        let index = Index::read(&original)?;
        let group_source = layout::group_source(job)?;
        let rules = Rules::read(&group_source, &index, &original, stored)?;
        let opts = PackOptions {
            width: stored[0] as i32,
            height: stored[1] as i32,
            padding: padding as i32,
            rotation: rotation(&p["rotation"], RotationMode::Auto),
            ..Default::default()
        };
        rules.audit(&charts, &opts, border as i32, &mut report)?;
        report.passed = Some(audit.is_valid() && report.result["constraints_passed"] == true);
    }
    Ok(report)
}

pub fn pack(job: &Job, dir: &Path) -> Result<Report> {
    let p = &job.params;
    let mut input = Charts::load(job.input("charts").unwrap())?;
    let resolution = size(p, "resolution_px", [2048, 2048]);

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
    options.rotation = rotation(&p["rotation"], RotationMode::Auto);
    let border = integer(p, "border_px", options.padding as usize) as i32;
    let index = Index::read(&input)?;
    let group_source = layout::group_source(job)?;
    let rules = Rules::read(&group_source, &index, &input, resolution)?;
    let charts = &index.charts;
    let name = p["uv_channel"]
        .as_str()
        .or(input.uv_channel.as_deref())
        .unwrap_or("uv0")
        .to_owned();
    let mut history = history::History::load(job, &input, &index, resolution, &name)?;
    let atlas = history::solve(
        &index,
        &rules,
        &options,
        border,
        history.as_mut(),
        p["reuse"] == "occupancy",
    )?;
    let mut cursor = vec![0usize; charts.len()];
    for (&i, tri) in index.reverse.iter().zip(input.corners.chunks_exact_mut(3)) {
        for point in tri {
            *point = (atlas.stored[i].points[cursor[i]] / dims(resolution)).to_array();
            cursor[i] += 1;
        }
    }
    input.normalize(&name, resolution);
    let mut report = Report::new(
        json!({"triangles":input.chart_ids.len(),"charts":charts.len(),"uv_channel":name,"fill_percent":atlas.fill_percent}),
    );
    if let Some(h) = &history {
        h.write(&index, &input, dir, options.padding, &mut report)?
    }
    if !rules.groups.is_empty() || p["preview_svg"] == true || history.is_some() {
        let audit = rules.audit(&input, &options, border, &mut report)?;
        if let Some(problem) = report.diagnostics.first() {
            return Err(Failure::runtime(
                "LAYOUT_CHECK_FAILED",
                "Stored UVs failed a layout constraint",
            )
            .target(problem.clone()));
        }
        report.result["attempts"] = json!(atlas.attempts);
        rules.write(dir, &input, &audit, p["preview_svg"] == true, &mut report)?;
    }
    input.write(dir, report)
}
