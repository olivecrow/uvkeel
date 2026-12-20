//! Geometry-only interchange for consumers of a verified, saved atlas.
use super::{layout::Index, study::Study, *};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use uv_tools::{
    packing, regions,
    validation::{self, ValidationOptions},
};

type Labels = BTreeMap<(u32, u32), Vec<[usize; 2]>>;
#[derive(Default)]
struct Region {
    labels: Labels,
    neighbors: BTreeSet<i32>,
    boundary: Vec<[[f64; 2]; 2]>,
}
fn topology(study: &Study, index: &Index, mut budget: usize) -> Result<Vec<Region>> {
    let mesh = study.mesh.as_ref().unwrap();
    let c = &study.charts;
    let mut regions: Vec<Region> = index.ids.iter().map(|_| Region::default()).collect();
    // Chain all incident corners. A mesh edge with three or more faces
    // connects every pair of charts on that edge.
    let mut edges = HashMap::<(u32, u32), usize>::new();
    let mut earlier = vec![usize::MAX; mesh.indices.len()];
    let mut inner = vec![false; mesh.indices.len()];
    for (i, &chart) in index.reverse.iter().enumerate() {
        if i % 8192 == 0 {
            crate::agent::check_cancel()?
        }
        let ranges = regions[chart]
            .labels
            .entry((mesh.part_ids[i], mesh.slots[i]))
            .or_default();
        if let Some(pair) = ranges.last_mut()
            && pair[1] == i
        {
            pair[1] += 1
        } else {
            ranges.push([i, i + 1])
        }
        for k in 0..3 {
            let (u, v) = (3 * i + k, 3 * i + (k + 1) % 3);
            let (a, b) = (mesh.indices[u], mesh.indices[v]);
            let (s, t) = if a < b { (u, v) } else { (v, u) };
            let Some(mut edge) = edges.insert((a.min(b), a.max(b)), u) else {
                continue;
            };
            earlier[u] = edge;
            while edge != usize::MAX {
                budget = budget.checked_sub(1).ok_or_else(|| {
                    Failure::runtime("CHECK_INCOMPLETE", "Region adjacency exceeded budget")
                })?;
                let prior = index.reverse[edge / 3];
                let other = 3 * (edge / 3) + (edge + 1) % 3;
                let (p, q) = if mesh.indices[edge] < mesh.indices[other] {
                    (edge, other)
                } else {
                    (other, edge)
                };
                if chart != prior {
                    regions[chart].neighbors.insert(index.ids[prior]);
                    regions[prior].neighbors.insert(index.ids[chart]);
                } else if c.corners[s] == c.corners[p]
                    && c.corners[t] == c.corners[q]
                    && c.weld_groups
                        .as_ref()
                        .is_none_or(|g| g[s] == g[p] && g[t] == g[q])
                {
                    inner[edge] = true;
                    inner[u] = true;
                }
                edge = earlier[edge];
            }
        }
    }
    for (i, &chart) in index.reverse.iter().enumerate() {
        for k in 0..3 {
            if !inner[3 * i + k] {
                regions[chart]
                    .boundary
                    .push([c.corners[3 * i + k], c.corners[3 * i + (k + 1) % 3]]);
            }
        }
    }
    Ok(regions)
}
pub fn run(job: &Job, dir: &Path) -> Result<Report> {
    let study = Study::load(job)?;
    let p = &job.params;
    let mesh = study.mesh.as_ref().unwrap();
    let c = &study.charts;
    let size = c
        .resolution_px
        .filter(|s| s.iter().all(|n| *n <= 32768))
        .ok_or_else(|| bad("Expected saved normalized charts up to 32768 pixels per axis"))?;
    let prior = Charts::load(job.input("reference_charts").unwrap())?;
    if prior.chart_ids != c.chart_ids
        || prior.source != c.source
        || prior.weld_groups != c.weld_groups
    {
        return Err(Failure::invalid(
            "CHART_MISMATCH",
            "Reference must match chart IDs, order, welds and binding",
        ));
    }
    let padding = number(p, "padding_px", 0.);
    let border = number(p, "border_px", padding);
    let check = validation::validate_with_border(
        &study::triangles(c),
        &ValidationOptions {
            width: study.scale.x,
            height: study.scale.y,
            padding,
            budget: integer(p, "budget", 90_000_000),
            ..Default::default()
        },
        border,
        None,
        &CANCEL,
    )
    .map_err(native)?;
    if check.incomplete {
        return Err(Failure::runtime(
            "CHECK_INCOMPLETE",
            "Region validation exceeded budget",
        ));
    }
    if !check.is_valid() {
        return Err(bad(
            "Region export requires valid stored geometry and margins. Run check for details",
        )
        .at("inputs.charts"));
    }
    let index = Index::read(c)?;
    let reference = Index::read(&prior)?;
    let regions = topology(&study, &index, integer(p, "budget", 90_000_000))?;
    let mut runs = Vec::with_capacity(regions.len());
    let neighbor_px = integer(p, "neighbor_px", padding.ceil() as usize).min(256) as u32;
    let mut total = 0;
    let mut items = Vec::with_capacity(regions.len());
    let pixels = study.scale.element_product();
    for (i, r) in regions.into_iter().enumerate() {
        let chart = &index.charts[i];
        let a = &reference.charts[i].points;
        let b = &chart.points;
        let transform = packing::fit_similarity(a, b)
            .ok_or_else(|| bad("No packing similarity for reference"))?;
        let error = a
            .iter()
            .zip(b)
            .map(|(&p, &q)| transform.transform_point(p, a[0]).distance(q))
            .fold(0., f64::max);
        if error > 12. * f32::EPSILON as f64 * study.scale.max_element() {
            return Err(Failure::invalid(
                "CHART_MISMATCH",
                "Packing is not a similarity of the reference",
            )
            .target(json!({"chart_id":index.ids[i],"max_error_px":error})));
        }
        let rot = transform.scaled_rot;
        let coverage = regions::coverage(b, size, &CANCEL).map_err(native)?;
        let bounds = history::bbox(chart, size, 0);
        let rect_area = (bounds[2] - bounds[0]) as f64 * (bounds[3] - bounds[1]) as f64;
        let area = b
            .chunks_exact(3)
            .map(|t| (t[1] - t[0]).perp_dot(t[2] - t[0]).abs() * 0.5)
            .sum::<f64>();
        total += coverage.texels;
        runs.push(coverage.runs);
        let labels:Vec<_>=r.labels.into_iter().map(|((part,material),ranges)|json!({
        "part":mesh.parts[part as usize],"material":mesh.materials[material as usize],"triangle_ranges":ranges
    })).collect();
        items.push(json!({
        "chart_id":index.ids[i],"surfaces":labels,"neighbors":r.neighbors,
        "bbox_px":bounds,"boundary_uv":r.boundary,"major_axis_px":regions::major_axis(b).map(|a|a.to_array()),
        "valid_texels":coverage.texels,"bbox_coverage":coverage.texels as f64/rect_area,
        "atlas_fraction":coverage.texels as f64/pixels,"area_px2":area,
        "rotation_deg":rot.y.atan2(rot.x).to_degrees(),"u_direction_px":rot.normalize().to_array(),
        "transform":{"input_origin":a[0].to_array(),"output_origin_px":transform.offset.to_array(),
            "matrix":[[rot.x,-rot.y],[rot.y,rot.x]],"max_error_px":error}
    }));
    }
    let neighbors = regions::texel_neighbors(&runs, neighbor_px, &CANCEL).map_err(native)?;
    for ((item, spans), nearby) in items.iter_mut().zip(runs).zip(neighbors) {
        item["runs_px"] = json!(spans);
        item["texel_neighbors"] = json!(nearby.iter().map(|&i| index.ids[i]).collect::<Vec<_>>());
    }
    let revision = history::revision(c);
    let mut data = json!({"schema_version":1,"kind":"uv_regions","mesh_revision":study.revision,
    "packing_revision":revision,"reference_revision":history::revision(&prior),
    "reference_space":prior.space,"reference_resolution_px":prior.resolution_px,
    "uv_channel":c.uv_channel,"resolution_px":size,"origin":"bottom_left","range_end":"exclusive",
    "padding_px":padding,"border_px":border,"neighbor_px":neighbor_px,"valid_texels":total,
    "atlas_fraction":total as f64/pixels});
    if let Some(source) = &c.source {
        data["source_part_id"] = json!(source.part_id);
        data["source_variant"] = json!(source.variant);
    }
    let count = items.len();
    data["charts"] = Value::Array(items);
    save(dir, "regions.json", &data)?;
    let mut report = Report::new(
        json!({"mesh_revision":study.revision,"packing_revision":revision,
    "charts":count,"valid_texels":total,"atlas_fraction":total as f64/pixels}),
    );
    report.files.push(("uv_regions", "regions.json".into()));
    Ok(report)
}
