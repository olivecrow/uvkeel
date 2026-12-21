//! Translate stable file IDs to library indices and serialize optional evidence.
use super::*;
use std::collections::{HashMap, HashSet};
use uv_tools::{
    packing::{self, Distribution, GroupLayout, LayoutAudit, LayoutError, PackGroup, PackOptions},
    types::{RotationMode, UvChart},
};

pub struct Index {
    pub charts: Vec<UvChart>,
    pub reverse: Vec<usize>,
    pub(super) ids: Vec<i32>,
    pub(super) lookup: HashMap<i32, usize>,
}
impl Index {
    pub fn read(input: &Charts) -> Result<Self> {
        let scale = input.resolution_px.map_or(DVec2::ONE, dims);
        let mut lookup = HashMap::new();
        let mut ids = Vec::new();
        let mut charts = Vec::new();
        let mut reverse = Vec::with_capacity(input.chart_ids.len());
        for (&id, tri) in input.chart_ids.iter().zip(input.corners.chunks_exact(3)) {
            let i = *lookup.entry(id).or_insert_with(|| {
                ids.push(id);
                charts.push(UvChart {
                    points: vec![],
                    weight: 1.,
                });
                charts.len() - 1
            });
            if i >= 65536 {
                return Err(bad("Too many packing charts"));
            }
            charts[i]
                .points
                .extend(tri.iter().map(|&p| DVec2::from_array(p) * scale));
            reverse.push(i)
        }
        Ok(Self {
            lookup,
            charts,
            reverse,
            ids,
        })
    }
}
pub fn rotation(v: &Value, default: RotationMode) -> RotationMode {
    match v.as_str() {
        Some("fixed") => RotationMode::Fixed,
        Some("quarter") => RotationMode::Quarter,
        Some("auto") => RotationMode::Auto,
        _ => default,
    }
}

/// Large chart selections can be shared between multiple jobs. Keep the same
/// validation and error paths for inline and file-based rules.
pub struct GroupSource<'a> {
    field: &'static str,
    values: std::borrow::Cow<'a, Value>,
    rotation: RotationMode,
}
pub fn group_source(job: &Job) -> Result<GroupSource<'_>> {
    use crate::agent::{MAX_JOB_BYTES, parse, schema::validate};
    use std::io::Read;
    let rotation = rotation(&job.params["rotation"], RotationMode::Auto);
    let Some(path) = job.input("groups") else {
        return Ok(GroupSource {
            field: "params.groups",
            values: std::borrow::Cow::Borrowed(&job.params["groups"]),
            rotation,
        });
    };
    if job.params.get("groups").is_some() {
        return Err(bad("Supply groups in inputs or params once").at("inputs.groups"));
    }
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(MAX_JOB_BYTES + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > MAX_JOB_BYTES {
        return Err(
            Failure::invalid("REQUEST_TOO_LARGE", "Group file exceeds request_bytes")
                .at("inputs.groups"),
        );
    }
    let groups = parse(&data, "inputs.groups")?;
    let schema = if job.op == "align" {
        super::schema::alignment_groups()
    } else {
        super::schema::groups()
    };
    validate(&groups, &schema, "inputs.groups")?;
    Ok(GroupSource {
        field: "inputs.groups",
        values: std::borrow::Cow::Owned(groups),
        rotation,
    })
}

pub struct Rules<'a> {
    field: &'static str,
    pub groups: Vec<PackGroup>,
    meta: Vec<&'a Value>,
    index: &'a Index,
    names: Vec<&'a str>,
}
impl<'a> Rules<'a> {
    pub fn read(
        source: &'a GroupSource<'_>,
        index: &'a Index,
        input: &Charts,
        dest: [u32; 2],
    ) -> Result<Self> {
        let mut rules = Self {
            field: source.field,
            groups: vec![],
            meta: vec![],
            names: vec![],
            index,
        };
        let mut used = HashSet::new();
        let mut assigned = HashSet::new();
        for (n, g) in source.values.as_array().into_iter().flatten().enumerate() {
            let name = g["name"].as_str().unwrap();
            let invalid = |field: &str, msg: &str| {
                Failure::invalid("INVALID_GROUP", msg)
                    .at(format!("{}[{n}].{field}", rules.field))
                    .target(json!({"group":name}))
            };
            if !used.insert(name) || name == "_unassigned" {
                return Err(invalid("name", "Duplicate or reserved name"));
            }
            let mut charts = Vec::new();
            for (i, value) in g["charts"].as_array().unwrap().iter().enumerate() {
                let id = value.as_i64().unwrap() as i32;
                let Some(&idx) = index.lookup.get(&id) else {
                    return Err(invalid(&format!("charts[{i}]"), "Unknown chart ID")
                        .target(json!({"group":name,"chart":id})));
                };
                if !assigned.insert(idx) {
                    return Err(invalid(
                        &format!("charts[{i}]"),
                        "A chart can belong to only one group",
                    )
                    .target(json!({"group":name,"chart":id})));
                }
                charts.push(idx)
            }
            let layout = match g["layout"].as_str() {
                Some("row") => GroupLayout::Row,
                Some("column") => GroupLayout::Column,
                Some("grid") => {
                    let cols = integer(g, "columns", 0);
                    if cols == 0 || cols > charts.len() {
                        return Err(invalid("columns", "Grid requires 1 to group size columns"));
                    }
                    GroupLayout::Grid(cols)
                }
                Some("preserve") => GroupLayout::Preserve,
                Some("pinned") => GroupLayout::Pinned,
                _ => GroupLayout::Free,
            };
            if !matches!(layout, GroupLayout::Grid(_)) && g.get("columns").is_some() {
                return Err(invalid("columns", "Only grid accepts columns"));
            }
            if !matches!(
                layout,
                GroupLayout::Grid(_) | GroupLayout::Row | GroupLayout::Column
            ) {
                for k in ["gap_px", "align", "distribute", "keep_order"] {
                    if g.get(k).is_some() {
                        return Err(invalid(
                            k,
                            "Only row, column and grid accept cell layout settings",
                        ));
                    }
                }
            }
            if layout == GroupLayout::Pinned && input.resolution_px != Some(dest) {
                return Err(invalid(
                    "layout",
                    "Pins require normalized charts at the destination resolution",
                ));
            }
            if g["keep_order"] == false {
                let area = |&i: &usize| {
                    let (lo, hi) = index.charts[i]
                        .points
                        .iter()
                        .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(lo, hi), &p| {
                            (lo.min(p), hi.max(p))
                        });
                    (hi - lo).element_product()
                };
                let areas: HashMap<_, _> = charts.iter().map(|i| (*i, area(i))).collect();
                charts.sort_by(|a, b| areas[b].total_cmp(&areas[a]))
            }
            let align = match g["align"].as_str() {
                Some("center") => DVec2::splat(0.5),
                Some("top") => DVec2::new(0.5, 1.),
                Some("bottom") => DVec2::new(0.5, 0.),
                Some("left") => DVec2::new(0., 0.5),
                Some("right") => DVec2::new(1., 0.5),
                Some("top_right") => DVec2::ONE,
                Some("top_left") => DVec2::Y,
                Some("bottom_right") => DVec2::X,
                _ => DVec2::ZERO,
            };
            let default = if layout == GroupLayout::Free {
                source.rotation
            } else {
                RotationMode::Fixed
            };
            rules.groups.push(PackGroup {
                charts,
                layout,
                align,
                rotation: rotation(&g["rotation"], default),
                density_scale: number(g, "density_scale", 1.),
                max_scale: g["max_scale"].as_f64(),
                distribute: if g["distribute"] == "centers" {
                    Distribution::Centers
                } else {
                    Distribution::Gaps
                },
                gap_px: g["gap_px"].as_f64(),
            });
            rules.meta.push(g);
            rules.names.push(name)
        }
        Ok(rules)
    }

    pub fn failure(&self, e: LayoutError) -> Failure {
        let mut err = native(e.cause);
        let group = e.group.or_else(|| {
            e.chart
                .and_then(|i| self.groups.iter().position(|g| g.charts.contains(&i)))
        });
        if let Some(i) = group {
            err = err.at(format!("{}[{i}]", self.field))
        }
        let mut target = json!({});
        if let Some(i) = group {
            target["group"] = json!(self.names[i])
        }
        if let Some(id) = e.chart.and_then(|i| self.index.ids.get(i)) {
            target["chart"] = json!(id)
        }
        if let Some(id) = e.other_chart.and_then(|i| self.index.ids.get(i)) {
            target["other_chart"] = json!(id)
        }
        if !e.detail.is_empty() {
            target["reason"] = json!(e.detail)
        }
        if group.is_none() && !self.names.is_empty() {
            target["groups"] = json!(self.names.iter().take(4).collect::<Vec<_>>());
            target["group_count"] = json!(self.names.len());
        }
        err.target(target)
    }

    pub fn audit(
        &self,
        stored: &Charts,
        options: &PackOptions,
        border: i32,
        report: &mut Report,
    ) -> Result<LayoutAudit> {
        let output = Index::read(stored)?;
        if output.ids != self.index.ids || output.reverse != self.index.reverse {
            return Err(Failure::invalid(
                "CHART_MISMATCH",
                "Expected the same source chart IDs in original triangle order",
            )
            .at("inputs.reference_charts"));
        }
        let audit = packing::inspect_layout(
            &self.index.charts,
            &output.charts,
            options,
            border,
            &self.groups,
            &CANCEL,
        )
        .map_err(|e| self.failure(e))?;
        let mut counts = [0usize; 5];
        let mut examples = [None; 5];
        let mut unassigned = false;
        let mut rotated = 0;
        for (i, c) in audit.charts.iter().enumerate() {
            unassigned |= c.group.is_none();
            rotated += usize::from(c.rotated);
            for (k, violated) in [
                c.rotation_violation,
                c.alignment_violation,
                c.density_violation,
                c.shape_violation,
                c.pin_moved,
            ]
            .into_iter()
            .enumerate()
            {
                if violated {
                    counts[k] += 1;
                    examples[k].get_or_insert(i);
                }
            }
        }
        let pins: usize = self
            .groups
            .iter()
            .filter(|g| g.layout == GroupLayout::Pinned)
            .map(|g| g.charts.len())
            .sum();
        report.result["groups"] = json!(self.groups.len() + usize::from(unassigned));
        report.result["scale_px_per_unit"] = json!(audit.scale_px_per_unit);
        report.result["rotated_charts"] = json!(rotated);
        report.result["pinned_charts"] = json!(pins);
        report.result["constraints_passed"] = json!(counts == [0; 5]);
        for (k, (key, code)) in [
            ("rotation_violations", "UV_ROTATION"),
            ("alignment_violations", "UV_ALIGNMENT"),
            ("density_violations", "UV_DENSITY"),
            ("shape_violations", "UV_SHAPE"),
            ("moved_pins", "UV_PIN_MOVED"),
        ]
        .iter()
        .enumerate()
        {
            report.result[key] = json!(counts[k]);
            if let Some(i) = examples[k] {
                let name = audit.charts[i]
                    .group
                    .map_or("_unassigned", |n| self.names[n]);
                report.diagnostics.push(json!({"code":code,"severity":"error","count":counts[k],"target":name,"chart":self.index.ids[i]}));
            }
        }
        Ok(audit)
    }
    pub fn write(
        &self,
        dir: &Path,
        stored: &Charts,
        audit: &LayoutAudit,
        svg: bool,
        report: &mut Report,
    ) -> Result<()> {
        let [w, h] = stored.resolution_px.unwrap();
        // The report follows layout order. The UV stream always stays in face order.
        let unassigned: Vec<_> = audit
            .charts
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.group.is_none().then_some(i))
            .collect();
        let members = self
            .groups
            .iter()
            .map(|g| g.charts.as_slice())
            .chain(std::iter::once(unassigned.as_slice()));
        let mut rows = vec![];
        let mut preview=svg.then(||format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}"><rect width="100%" height="100%" fill="#151b25"/><g transform="translate(0,{h}) scale(1,-1)">"##));
        let positions = if svg {
            Some(Index::read(stored)?)
        } else {
            None
        };
        for (i, indices) in members.enumerate().filter(|(_, v)| !v.is_empty()) {
            crate::agent::check_cancel()?;
            let name = self.names.get(i).copied().unwrap_or("_unassigned");
            let meta = self.meta.get(i).copied().unwrap_or(&Value::Null);
            let layout = meta["layout"].as_str().unwrap_or("free");
            let color = match i {
                0 => "#e4bc79".into(),
                1 => "#ac7051".into(),
                2 => "#53c5d4".into(),
                _ => format!("hsl({},65%,65%)", (i * 137) % 360),
            };
            let area: f64 = indices.iter().map(|&j| audit.charts[j].area_px2).sum();
            let physical = meta["surface_area_m2"].as_f64().map(|a| (area / a).sqrt());
            let mut items = Vec::with_capacity(indices.len());
            for &j in indices {
                let id = self.index.ids[j];
                let c = &audit.charts[j];
                items.push(
                    json!({"chart":id,"rotation_deg":c.rotation_deg,"scale_px_per_unit":c.scale,
                    "area_px2":c.area_px2,"rotated":c.rotated,"passed":c.passed()}),
                );
                if let (Some(s), Some(coords)) = (&mut preview, &positions) {
                    use std::fmt::Write;
                    write!(s, r#"<path id="chart-{id}" fill="{color}" d=""#).unwrap();
                    for t in coords.charts[j].points.chunks_exact(3) {
                        write!(
                            s,
                            "M{:.3} {:.3}L{:.3} {:.3} {:.3} {:.3}Z",
                            t[0].x, t[0].y, t[1].x, t[1].y, t[2].x, t[2].y
                        )
                        .unwrap();
                    }
                    s.push_str("\"/>\n");
                }
            }
            let density = if layout == "pinned" {
                1.
            } else {
                audit.scale_px_per_unit * number(meta, "density_scale", 1.)
            };
            rows.push(json!({"name":name,"layout":layout,"color":color,"area_px2":area,"fill_percent":area*100./(w as f64*h as f64),
                "scale_px_per_unit":density,"pixels_per_metre":physical,"charts":items,
                "rotated_charts":indices.iter().filter(|&&j|audit.charts[j].rotated).count(),
                "passed":indices.iter().all(|&j|audit.charts[j].passed())}));
        }
        save(
            dir,
            "layout.json",
            &json!({"schema_version":1,"kind":"uv_layout","resolution_px":[w,h],"groups":rows,"summary":report.result}),
        )?;
        report.files.push(("uv_layout", "layout.json".into()));
        if let Some(mut s) = preview {
            s.push_str("</g></svg>");
            fs::write(dir.join("layout.svg"), s)?;
            report.files.push(("uv_layout_svg", "layout.svg".into()));
        }
        Ok(())
    }
}
