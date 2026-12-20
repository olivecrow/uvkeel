use crate::agent::schema::{Spec, count, object, text};
use serde_json::{Value, json};
use uv_tools::{MAX_TRIANGLES, mapping::MAX_VERTICES, overlay};

pub fn describe(doc: &mut Value) {
    doc["features"] = json!([
        "file_jobs",
        "stdin",
        "corner_uvs",
        "uv_attachment",
        "cpu",
        "pack_groups",
        "pinned_charts",
        "layout_check",
        "layout_svg",
        "border_px",
        "chart_quality",
        "selective_relax",
        "layout_reuse",
        "layout_changes",
        "uv_regions",
        "shared_elements",
        "element_selection",
        "chart_transforms",
        "trim",
        "stack"
    ]);
    doc["formats"] = json!([
        "triangulated_obj",
        "uv_charts_v1",
        "uv_handoff_export_v1",
        "uv_selection_v1",
        "png"
    ]);
    doc["limits"]["triangles"] = json!(MAX_TRIANGLES);
    doc["limits"]["vertices"] = json!(MAX_VERTICES);
    doc["limits"]["packing_charts"] = json!(65536);
    doc["limits"]["workers"] = json!(16);
    doc["limits"]["overlay"] = json!({
        "pixels":overlay::MAX_PIXELS, "side_px":overlay::MAX_SIDE,
        "abs_uv":overlay::MAX_ABS_UV, "samples":overlay::MAX_SAMPLES
    });
}
fn resolution(min: u32, max: u32, default: &str) -> Value {
    json!({"type":"array","items":{"type":"integer","minimum":min,"maximum":max},
        "minItems":2,"maxItems":2,"description":default})
}
fn vector(default: [i32; 3]) -> Value {
    json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"default":default})
}
pub(super) fn groups() -> Value {
    let fields = json!({
        "name":{"type":"string","minLength":1,"maxLength":96,"description":"Unique group name. _unassigned is reserved."},
        "charts":{"type":"array","minItems":1,"maxItems":65536,"items":{"type":"integer","minimum":0,"maximum":i32::MAX},"description":"Source chart IDs in layout order, once each across all groups."},
        "layout":{"enum":["free","row","column","grid","preserve","pinned"],"default":"free","description":"Free places charts independently. Preserve moves the set together. Pinned locks UVs. Rows go right and columns go up."},
        "rotation":{"enum":["fixed","quarter","auto"],"description":"Fixed prevents turning, while translation and scaling remain possible. Free inherits global rotation. Other groups default to fixed. Pinned requires fixed."},
        "density_scale":{"type":"number","exclusiveMinimum":0,"default":1,"description":"Multiplies the moving group’s linear scale. At 0.5 each side halves for a given pack scale."},
        "max_scale":{"type":"number","exclusiveMinimum":0,"description":"Cap pixels per input unit for this moving group. Limits the common scale."},
        "surface_area_m2":{"type":"number","exclusiveMinimum":0,"description":"Optional total 3D surface area for measured pixels per metre."},
        "columns":{"type":"integer","minimum":1,"maximum":65536,"description":"Grid only, required, at most the group size."},
        "align":{"enum":["bottom","top","left","right","center","bottom_left","bottom_right","top_left","top_right"],"description":"Row, column or grid cell alignment, default bottom left."},
        "keep_order":{"type":"boolean","default":true,"description":"Row, column or grid. False orders by descending bounding area."},
        "distribute":{"enum":["gaps","centers"],"default":"gaps","description":"Row, column or grid. Equal cell gaps or equidistant centers."},
        "gap_px":{"type":"number","minimum":0,"maximum":32768,"description":"Row, column or grid. Defaults to padding_px and cannot be smaller."}
    });
    json!({"type":"array","minItems":1,"maxItems":65536,
        "description":"Unlisted IDs stay free. For check, include inputs.reference_charts and repeat the packing rules.",
        "items":object(fields,&["name","charts"])})
}

// A saved layout can constrain a translation, but align never creates cells
// or chooses a packing scale. Use the same subset for group files and inline.
pub(super) fn alignment_groups() -> Value {
    let mut schema = groups();
    schema["description"] = json!(
        "Existing membership and orientation constraints only. Use pack for new arrangements, spacing and density rules."
    );
    let fields = schema["items"]["properties"].as_object_mut().unwrap();
    fields.retain(|k, _| {
        matches!(
            k.as_str(),
            "name" | "charts" | "layout" | "columns" | "rotation"
        )
    });
    fields.get_mut("layout").unwrap()["description"] = json!(
        "Pinned members stay fixed. Row, column, grid and preserve require a common translation of every member. Unlisted IDs are free."
    );
    fields.get_mut("rotation").unwrap()["description"] = json!(
        "Free groups default to auto. Quarter allows explicit multiples of 90 degrees. Fixed prevents turns. Restricted groups cannot flip, stack, fit trims or auto-orient. Pinned requires fixed."
    );
    schema
}

pub fn spec(op: &str) -> Spec {
    if op == "vertex_locks" {
        return lock_spec();
    }
    if matches!(op, "shared" | "select") {
        return selection_spec(op == "select");
    }
    let mesh = json!({"type":"string","minLength":1,"description":"Triangulated OBJ in metres or uv_handoff_export.json"});
    let charts = json!({"type":"string","minLength":1,"description":"uv_charts v1 JSON, one chart ID and three ordered UV corners per triangle"});
    let workers = json!({"type":"integer","minimum":1,"maximum":16,"default":4});
    let channel = json!({"type":"string","minLength":1,"description":"UV name. Defaults to the stored name, otherwise uv0."});
    let angle = json!({"type":"number","minimum":0,"maximum":180,"default":65,"description":"In auto mode, cut edges where the angle between face normals exceeds this threshold."});
    let mode = json!({"enum":["auto","seams","planar","manual"],"default":"auto","description":"Auto splits by angle. Seams requires stored UVs. Planar projects connected flat patches. Manual skips angle cuts. The unwrap job writes local coordinates. The map job always writes normalized UVs."});
    let mut inputs = object(json!({"mesh":mesh}), &["mesh"]);
    let mut writes: &'static [&'static str] = &[
        "charts.json",
        "uv_attachment.json if bound",
        "keel_result.json",
    ];
    let (params, mut result) = match op {
        "overlay" => {
            writes = &["overlay.png", "keel_result.json"];
            inputs = object(
                json!({
                    "texture":{"type":"string","minLength":1,"description":"Static PNG, up to 8 bits per channel. Match saved chart dimensions exactly."},
                    "charts":{"type":"string","minLength":1,"description":"Normalized uv_charts v1. Supply either charts or mesh."},
                    "mesh":mesh,
                    "chart_ids":{"type":"string","minLength":1,"description":"Mesh only. Optional nonnegative chart ID per face in original order."}
                }),
                &["texture"],
            );
            inputs["oneOf"] = json!([{"required":["mesh"]},{"required":["charts"]}]);
            inputs["dependentRequired"] = json!({"chart_ids":["mesh"]});
            let style = json!({
                "line_color":{"type":"string","pattern":"^#[0-9a-fA-F]{6}$","minLength":7,"maxLength":7,"default":"#00FFFF","description":"#RRGGBB in stored sample values."},
                "line_width_px":{"type":"integer","minimum":1,"maximum":overlay::MAX_WIDTH,"default":2,"description":"Antialiased stroke width at texture resolution."},
                "opacity":{"type":"number","minimum":0,"maximum":1,"default":1,"description":"Source-over opacity, applied once per pixel."},
                "edges":{"enum":["boundary","all"],"default":"boundary","description":"Outline each chart or include interior triangle edges."}
            });
            let mut params = style.clone();
            params["uv_channel"] = channel;
            (
                params,
                object(
                    json!({
                        "resolution_px":resolution(1,overlay::MAX_SIDE,"Native texture width and height. UV origin bottom left, U right and V up."),
                        "uv_channel":text(),"uv_revision":text(),"triangles":count(),"charts":count(),
                        "outside_corners":count(),"covered_pixels":count(),
                        "style":object(style,&["line_color","line_width_px","opacity","edges"])
                    }),
                    &[
                        "resolution_px",
                        "uv_channel",
                        "uv_revision",
                        "triangles",
                        "charts",
                        "outside_corners",
                        "covered_pixels",
                        "style",
                    ],
                ),
            )
        }
        "quality" => {
            writes = &[];
            inputs = study_inputs(false);
            (
                study_params(),
                object(
                    json!({"complete":{"const":true},"space":text(),"surface_measured":{"type":"boolean"},
              "mesh_revision":{"type":["string","null"]},"resolution_px":{"type":["array","null"]},"chart_count":count(),"mirrored_charts":count(),"mixed_winding_charts":count(),
              "overlaps":{"type":"integer","minimum":0,"description":"Overlapping triangle pairs within charts."},"summary":{"type":"object","description":"Check flipped and collapsed separately. Flipped faces have distortion samples. Collapsed faces contribute only to the denominator of distortion percentages."},"problem_charts":{"type":"array"},"charts":{"type":"array"},
              "parts":{"type":"array"},"materials":{"type":"array"},"examples":{"type":"array"},"examples_truncated":{"type":"boolean"}}),
                    &[
                        "complete",
                        "surface_measured",
                        "chart_count",
                        "summary",
                        "problem_charts",
                        "overlaps",
                    ],
                ),
            )
        }
        "relax" => {
            writes = &[
                "charts.json",
                "relax.json",
                "uv_attachment.json if bound",
                "keel_result.json",
            ];
            inputs = study_inputs(true);
            inputs["properties"]["selection"] = json!({"type":"string","minLength":1,"description":"selection.json from select on this exact mesh and UV revision. Requires params.charts = selection."});
            inputs["properties"]["seams"] = json!({"type":"string","minLength":1,"description":"Zero-based position edge pairs to lock."});
            let mut p = study_params();
            let fields = p.as_object_mut().unwrap();
            fields.remove("max_examples");
            fields.remove("detail");
            let indices = json!({"type":"array","minItems":1,"items":{"type":"integer","minimum":0,"maximum":i32::MAX}});
            fields.insert("charts".into(),json!({"oneOf":[indices,{"const":"violations"},{"const":"selection"}],"description":"Use IDs, violations for charts above distortion limits, or selection for the vertices or edge endpoints in inputs.selection."}));
            for (key, description) in [
                (
                    "pinned_vertices",
                    "Lock these mesh position indices wherever they occur in the selected charts.",
                ),
                (
                    "pinned_corners",
                    "Lock each UV vertex by flat corner index, 3 * triangle_id + local corner. Other seam sides stay independent.",
                ),
                (
                    "soft_vertices",
                    "Let these boundary vertices move against a spring. Explicit locks still apply.",
                ),
                (
                    "fixed_boundary_charts",
                    "Use fixed boundary mode for these charts. Individual soft_vertices can still move against a spring.",
                ),
            ] {
                let mut field = indices.clone();
                field["description"] = json!(description);
                fields.insert(key.into(), field);
            }
            fields.extend(json!({
             "independent_charts":{"type":"boolean","default":false,"description":"Treat normalized UVs as separate pre-pack charts. Local charts are always independent."},
             "boundary":{"enum":["fixed","soft","free"],"default":"fixed","description":"Keep boundary vertices still, resist movement, or allow movement subject to other locks."},
             "boundary_weight":{"type":"number","exclusiveMinimum":0,"default":0.18,"description":"Higher values resist movement of soft boundary vertices more strongly."},
             "preserve_direction":{"type":"boolean","default":true,"description":"Remove net rotation of each chart. Individual edges may change direction."},
             "lock_material_boundaries":{"type":"boolean","default":true,"description":"Pin material edges even with free boundaries. False removes this lock and keeps material assignments. Split UVs stay independent."},
             "area_tolerance":{"type":"number","minimum":0,"maximum":1,"default":0.0001,"description":"Maximum relative UV area change per chart after rounding. 0.0001 means 0.01%."},
             "iterations":{"type":"integer","minimum":1,"maximum":10000,"default":128,"description":"Maximum solver iterations per selected chart."},
             "stop_when_met":{"type":"boolean","default":false,"description":"Skip charts within limits. At budgets above 256, try a short solve before spending the remaining iterations."},
             "max_seconds":{"type":"number","exclusiveMinimum":0,"maximum":3600,"description":"Shared solver budget. Audits and I/O are additional."}
            }).as_object().unwrap().clone());
            (
                p,
                object(
                    json!({"changed_charts":{"type":"array"},"changed_corners":count(),"selected_charts":count(),
                "before":{"type":"object","description":"Measurements on selected charts only."},"after":{"type":"object","description":"Same selected charts after accepted edits. Run quality on charts.json for the whole mesh."},"time_limit_reached":{"type":"boolean"}}),
                    &["changed_charts", "changed_corners", "before", "after"],
                ),
            )
        }
        "regions" => {
            writes = &["regions.json", "keel_result.json"];
            inputs = object(
                json!({"mesh":mesh,"charts":charts,"reference_charts":{"type":"string","minLength":1,"description":"The exact pre-pack input. Each saved chart must match it by translation, rotation and uniform scale."},"chart_ids":text()}),
                &["mesh", "charts", "reference_charts"],
            );
            inputs["properties"]["charts"]["description"] = json!(
                "Saved normalized atlas. It supplies the size. Omit resolution_px, groups and rotation. Repeat both check margins."
            );
            (
                json!({"source_channel":text(),"mesh_revision":text(),"neighbor_px":{"type":"integer","minimum":0,"maximum":256,"description":"Empty pixel cells between neighboring regions in Chebyshev distance. Defaults to ceil(padding_px), capped at 256."},"budget":{"type":"integer","minimum":1,"maximum":9007199254740991u64,"default":90000000},
                "padding_px":{"type":"number","minimum":0,"default":0,"description":"Minimum gap between charts in pixels. Repeat the check value."},"border_px":{"type":"number","minimum":0,"description":"Repeat the check border. Omitting it applies padding_px at the tile edge and can reject an atlas with a smaller border."}}),
                object(
                    json!({"mesh_revision":text(),"packing_revision":text(),"charts":count(),"valid_texels":count(),"atlas_fraction":{"type":"number"}}),
                    &[
                        "mesh_revision",
                        "packing_revision",
                        "charts",
                        "valid_texels",
                        "atlas_fraction",
                    ],
                ),
            )
        }
        "check" => {
            writes = &[];
            inputs = object(
                json!({"mesh":mesh,"charts":charts,
                "reference_charts":{"type":"string","minLength":1,"description":"Original UV charts for independent layout checks. Same face IDs and order. Use integer pack margins."},
                "chart_ids":{"type":"string","minLength":1,"description":"Mesh sidecar with one nonnegative chart ID per triangle, in face order."}}),
                &[],
            );
            inputs["oneOf"] = json!([{"required":["mesh"]},{"required":["charts"]}]);
            inputs["dependentRequired"] = json!({"chart_ids":["mesh"],"reference_charts":["charts"],"groups":["reference_charts"]});
            (
                json!({"uv_channel":channel,"resolution_px":resolution(1,u32::MAX,"[width,height] in px. Stored size or 2048 square."),
                "padding_px":{"type":"number","minimum":0,"default":0,"description":"Minimum gap between distinct charts. Repeat the pack value explicitly."},
                "border_px":{"type":"number","minimum":0,"description":"Atlas margin, defaults to padding_px."},
                "groups":groups(),"rotation":{"enum":["fixed","quarter","auto"],"default":"auto","description":"Requires reference_charts."},
                "budget":{"type":"integer","minimum":1,"maximum":9007199254740991u64,"default":8000000,"description":"Exact comparison limit"}}),
                object(
                    json!({"checked_triangles":count(),"overlaps":count(),"padding_violations":count(),"collapsed":count(),"outside":count(),"complete":{"const":true}}),
                    &[
                        "checked_triangles",
                        "overlaps",
                        "padding_violations",
                        "collapsed",
                        "outside",
                        "complete",
                    ],
                ),
            )
        }
        "pack" => {
            inputs = object(
                json!({"charts":charts,
                    "previous_charts":{"type":"string","minLength":1,"description":"Last normalized Float32 atlas. Freezes unmodified IDs by default."},
                    "previous_reference":{"type":"string","minLength":1,"description":"Exact pre-pack charts of previous_charts. Required for local edits."}
                }),
                &["charts"],
            );
            inputs["dependentRequired"] = json!({"previous_reference":["previous_charts"]});
            writes = &[
                "charts.json",
                "uv_attachment.json if bound",
                "layout.json if groups, preview_svg or previous_charts",
                "layout.svg if preview_svg",
                "changes.json if previous_charts",
                "keel_result.json",
            ];
            (
                json!({"uv_channel":channel,"resolution_px":resolution(32,32768,"[width,height] in px. Default 2048 square."),
              "padding_px":{"type":"integer","minimum":0,"maximum":16383,"default":4,"description":"Minimum pixel gap between different chart IDs, including members of one group. Use less than half the shorter atlas edge."},
              "border_px":{"type":"integer","minimum":0,"maximum":16383,"description":"Atlas margin, defaults to padding_px. Less than half the shorter edge."},
              "reuse":{"enum":["stable","occupancy"],"description":"With previous_charts, default stable preserves unchanged charts. Occupancy also tries a full pack."},
              "changed_charts":{"type":"array","minItems":1,"items":{"type":"integer","minimum":0,"maximum":i32::MAX},"description":"Additional changed IDs, e.g. geometry edits with identical UVs."},
              "groups":groups(),"preview_svg":{"type":"boolean","default":false,"description":"Write a group-colored SVG and layout metrics."},
              "workers":workers,"seed":{"type":"integer","minimum":i32::MIN,"maximum":i32::MAX,"default":37},
              "max_attempts":{"type":"integer","minimum":0,"maximum":i32::MAX,"default":0,"description":"Cap placement attempts. Zero leaves the search to its time and fill limits."},
              "max_seconds":{"type":"number","exclusiveMinimum":0,"maximum":120,"default":5,"description":"Search budget. Completing and verifying a placement may take longer."},
              "target_percent":{"type":"number","exclusiveMinimum":0,"maximum":100,"default":75,"description":"Stop searching once a verified placement reaches this fill. Lower fill can still succeed."},
              "rotation":{"enum":["auto","quarter","fixed"],"default":"auto","description":"Allow hull alignment and turns, quarter turns only, or no rotation."},"boxes_only":{"type":"boolean","default":false,"description":"Restrict placement to bounding boxes. Contour searches can fit charts into unused cavities."}}),
                object(
                    json!({"triangles":count(),"charts":count(),"uv_channel":text(),"fill_percent":{"type":"number"}}),
                    &["triangles", "charts", "uv_channel", "fill_percent"],
                ),
            )
        }
        "unwrap" => {
            writes = &["charts.json", "keel_result.json"];
            (
                json!({"mode":mode,"hard_angle_deg":angle,"workers":workers,"source_channel":text(),
                "source_resolution_px":resolution(1,u32::MAX,"Source [width,height] in px. Default [1,1].")}),
                object(
                    json!({"triangles":count(),"charts":count(),"repaired":count()}),
                    &["triangles", "charts", "repaired"],
                ),
            )
        }
        "align" => {
            inputs = study_inputs(false);
            inputs["required"] = json!(["charts"]);
            inputs["properties"]["charts"] = charts;
            inputs["properties"]["charts"]["description"] = json!(
                "Required local or normalized uv_charts v1 with up to 65536 distinct IDs. Preserves the saved partition."
            );
            inputs["properties"]["mesh"]["description"] = json!(
                "Matching triangulated OBJ in metres or original handoff. Required for world_up, normalize_density, rectify or mesh_revision."
            );
            writes = &[
                "charts.json",
                "uv_attachment.json if normalized and bound",
                "keel_result.json",
            ];
            inputs["properties"]["groups"] = json!({"type":"string","minLength":1,"description":"Group constraints matching params.groups. Omit pack-only fields. Supply either a file or inline groups."});
            let ids = json!({"type":"array","items":{"type":"integer","minimum":0,"maximum":i32::MAX},"minItems":1,"uniqueItems":true});
            let mut params = edit_params();
            params.as_object_mut().unwrap().extend(json!({
                "charts":ids,"pinned_charts":ids,"groups":alignment_groups(),
                "resolution_px":resolution(1,u32::MAX,"Optional exact match to the stored normalized dimensions. Never resizes."),
                "uv_channel":{"type":"string","minLength":1,"description":"Expected stored channel. No renaming."},
                "source_channel":text(),"uv_revision":text(),"mesh_revision":text()
            }).as_object().unwrap().clone());
            let mut result = edit_result();
            result.as_object_mut().unwrap().extend(json!({
                "space":{"enum":["local","normalized"]},"selected_charts":count(),"pinned_charts":count(),"changed_charts":count(),
                "previous_revision":text(),"resolution_px":{"type":["array","null"]},"mesh_revision":{"type":["string","null"]},"uv_channel":{"type":["string","null"]}
            }).as_object().unwrap().clone());
            (
                params,
                object(
                    result,
                    &[
                        "space",
                        "selected_charts",
                        "pinned_charts",
                        "changed_charts",
                        "previous_revision",
                        "uv_revision",
                        "triangles",
                        "intentional_stacks",
                        "mirrored_charts",
                        "recovered_quads",
                        "resolution_px",
                        "uv_channel",
                        "mesh_revision",
                    ],
                ),
            )
        }
        "map" => {
            inputs["properties"]["seams"] = json!({"type":"string","minLength":1,"description":"JSON array of zero-based OBJ position index pairs"});
            let flag = |description: &str| json!({"type":"boolean","default":false,"description":description});
            let mut params = json!({"mapping":{"enum":["unwrap","plane","faces","box","cylindrical","spherical","strip","edit"],"default":"unwrap","description":"All map methods write normalized UVs. Plane uses one frame. Faces uses one per coplanar patch. For local patches run the unwrap job with mode planar. Strip straightens quads. Edit requires stored UVs."},
                "mode":mode,"hard_angle_deg":angle,"workers":workers,"uv_channel":channel,"source_channel":text(),
                "resolution_px":resolution(1,u32::MAX,"[width,height] in px. Default 2048 square."),
                "tile_origin":vector([0,0,0]),
                "radius":{"type":"number","minimum":0,"default":0,"description":"Polar radius in metres. Zero infers it. Cylinder repeats replace radius."},
                "circumference_repeats":{"type":"number","minimum":0,"default":0,"description":"Positive values set the polar U period in tile widths. Zero uses circumference and density."},
                "fallback":{"enum":["reject","unwrap","faces"],"default":"reject","description":"Strip only. Handles triangles outside recovered quads."},
                "u_axis":vector([1,0,0]),"v_axis":vector([0,1,0]),"axis":vector([0,1,0]),"seam_direction":vector([-1,0,0]),
                "keep_index_seams":flag("Keep cuts at split input vertex indices, even at equal XYZ."),
                "split_materials":flag("Separate charts where the material changes."),
                "use_input_uv_seams":flag("Cut at discontinuities in existing UVs unless mode is manual."),
                "align_world_up":flag("For unwrap mapping, rotate each chart toward world up.")});
            params
                .as_object_mut()
                .unwrap()
                .extend(edit_params().as_object().unwrap().clone());
            let mut result = edit_result();
            result.as_object_mut().unwrap().extend(json!({
                "charts":count(),"uv_channel":text(),"applied_seams":count(),"strip_count":count(),"fallback_triangles":count(),
                "self_overlaps":{"type":"integer","minimum":0,"description":"Charts failing the Float32 audit, including collapse. Inspect with quality."}
            }).as_object().unwrap().clone());
            (
                params,
                object(
                    result,
                    &[
                        "triangles",
                        "charts",
                        "uv_channel",
                        "applied_seams",
                        "self_overlaps",
                        "uv_revision",
                        "intentional_stacks",
                        "recovered_quads",
                        "strip_count",
                        "fallback_triangles",
                    ],
                ),
            )
        }
        _ => unreachable!(),
    };
    if matches!(op, "pack" | "check") {
        inputs["properties"]["groups"] = json!({"type":"string","minLength":1,
            "description":"Reusable JSON array matching params.groups, up to request_bytes. Supply only one of the two."});
        let fields = result["properties"].as_object_mut().unwrap();
        for key in [
            "groups",
            "rotated_charts",
            "pinned_charts",
            "rotation_violations",
            "alignment_violations",
            "density_violations",
            "shape_violations",
            "moved_pins",
        ] {
            fields.insert(key.into(), count());
        }
        fields.insert("constraints_passed".into(), json!({"type":"boolean"}));
        fields.insert(
            "scale_px_per_unit".into(),
            json!({"type":"number","minimum":0}),
        );
        if op == "pack" {
            fields.insert("attempts".into(), count());
            for key in ["reuse", "reuse_reason", "packing_revision"] {
                fields.insert(key.into(), text());
            }
            for key in ["moved_charts", "affected_charts"] {
                fields.insert(key.into(), count());
            }
        }
    }
    Spec {
        inputs,
        params: object(params, if op == "relax" { &["charts"] } else { &[] }),
        result,
        writes,
        preview: false,
    }
}

fn study_inputs(require_mesh: bool) -> Value {
    let mut inputs = object(
        json!({"mesh":{"type":"string","minLength":1,"description":"Triangulated OBJ in metres or handoff, same face and corner order as charts. Required for surface metrics."},
 "charts":{"type":"string","minLength":1,"description":"Local or normalized uv_charts. Omit to use mesh UVs."},
 "chart_ids":{"type":"string","minLength":1,"description":"Path to one ID per triangle. With an OBJ, use it from the first lookup to keep authored IDs. Must agree with charts if supplied."}}),
        if require_mesh { &["mesh"] } else { &[] },
    );
    inputs["anyOf"] = json!([{"required":["mesh"]},{"required":["charts"]}]);
    inputs["dependentRequired"] = json!({"chart_ids":["mesh"]});
    inputs
}
fn study_params() -> Value {
    json!({"resolution_px":resolution(1,32768,"Aspect ratio for a bare mesh with UVs. Default [1,1]."),
 "mesh_revision":{"type":"string","minLength":1,"description":"Optional expected geometry hash from quality."},
 "source_channel":text(),"max_axis_ratio":{"type":"number","minimum":1,"default":1.5,"description":"Ratio of largest to smallest local stretch. One means equal stretch in both directions. Requires mesh."},
 "max_linear_distortion":{"type":"number","minimum":1,"description":"Limit local stretch or compression relative to chart density. Requires mesh."},
 "max_area_distortion":{"type":"number","minimum":1,"description":"Limit relative area expansion or contraction as a factor of one or more. Requires mesh."},
 "budget":{"type":"integer","minimum":1,"maximum":9007199254740991u64,"default":90000000},
 "max_examples":{"type":"integer","minimum":0,"maximum":1024,"default":16},
 "detail":{"enum":["all","issues","summary"],"default":"all","description":"Include all chart rows, only failing rows, or skip chart, part and material breakdowns."}})
}

fn element_schema() -> Value {
    let vector =
        |n: usize| json!({"type":"array","minItems":n,"maxItems":n,"items":{"type":"number"}});
    let vertex = object(
        json!({
            "vertex_id":count(), "vertex_corner":count(), "position_m":vector(3),
            "uv":vector(2), "weld_group":count(), "obj_vt":count()
        }),
        &["vertex_id", "vertex_corner", "position_m", "uv"],
    );
    let incident = object(
        json!({
            "triangle_id":count(),"corner":count(),"part":{"type":"string"},"material":{"type":"string"},
            "reversed":{"type":"boolean","description":"Face edge runs opposite to the first occurrence."}
        }),
        &["triangle_id", "corner", "part", "material"],
    );
    object(
        json!({
            "corner":{"type":"integer","minimum":0,"description":"First face occurrence. Use as a vertex_corners or edge_corners seed."},
            "reference_corner":{"type":"integer","minimum":0,"description":"Seed occurrence identifying the match group."},
            "chart_id":count(),"seed":{"type":"boolean"},
            "same_mesh":{"type":"boolean","description":"Same source indices as the reference, ignoring endpoint order."},
            "reversed":{"type":["boolean","null"],"description":"Edge direction relative to the reference in match_by space. Null for coincident endpoints."},
            "vertices":{"type":"array","minItems":1,"maxItems":2,"items":vertex},
            "incidents":{"type":"array","minItems":1,"items":incident}
        }),
        &[
            "corner",
            "reference_corner",
            "chart_id",
            "seed",
            "same_mesh",
            "vertices",
            "incidents",
        ],
    )
}

fn selection_spec(select: bool) -> Spec {
    let vertex = json!({"type":"integer","minimum":0,"maximum":MAX_VERTICES-1});
    let corners = json!({"type":"array","minItems":1,
        "items":{"type":"integer","minimum":0,"maximum":3*MAX_TRIANGLES-1}});
    let mut params = object(
        json!({
            "vertices":{"type":"array","minItems":1,"items":vertex,"description":"Zero-based mesh position indices. Subtract one from positive OBJ v indices."},
            "edges":{"type":"array","minItems":1,"items":{"type":"array","minItems":2,"maxItems":2,"items":vertex},
                "description":"Pairs of zero-based position indices. OBJ positions 5 and 6 become [4,5]. Both endpoints must match in either order."},
            "vertex_corners":corners, "edge_corners":corners,
            "chart_id":{"type":"integer","minimum":0,"maximum":i32::MAX,"description":"Scope the seeds only. Matches may belong to any chart."},
            "match_by":{"enum":["mesh","position_3d","position_uv"],"default":"position_3d",
                "description":"Compare mesh indices, exact XYZ or exact UV. No welding or tolerance."},
            "mesh_revision":text(), "uv_revision":text(), "source_channel":text(),
            "resolution_px":resolution(1,32768,"For bare mesh UVs. Use the same size for relax."),
            "offset":{"type":"integer","minimum":0,"maximum":3*MAX_TRIANGLES,"default":0},
            "limit":{"type":"integer","minimum":1,"maximum":16384,"default":128,
                "description":"Page size for elements. Counts and saved selections cover every match."}
        }),
        &[],
    );
    params["properties"]["vertex_corners"]["description"] =
        json!("One UV vertex per flat corner 3*triangle_id + local corner.");
    params["properties"]["edge_corners"]["description"] =
        json!("Outgoing edge at each flat corner, wrapping inside its triangle.");
    params["oneOf"] = json!([{"required":["vertices"]},{"required":["edges"]},{"required":["vertex_corners"]},{"required":["edge_corners"]}]);
    if select {
        params["properties"]["include_shared"] = json!({"type":"boolean","default":false,
            "description":"Also select matches across indices, seams and charts using match_by. Otherwise use one unambiguous UV copy per seed."});
    }
    let result = object(
        json!({
            "element":{"enum":["vertex","edge"]},"match_by":text(),"mesh_revision":text(),"uv_revision":text(),
            "chart_ids":{"type":"array","items":count()},"seed_count":count(),"added_count":count(),
            "element_count":count(),"vertex_count":count(),"corner_count":count(),
            "shared_groups":count(),"cross_chart_groups":count(),"different_index_groups":count(),
            "elements":{"type":"array","items":element_schema(),"description":"Group UV elements by reference_corner."},
            "next_offset":{"type":["integer","null"],"description":"Request this offset to continue. Null on the last page."}
        }),
        &[
            "element",
            "match_by",
            "mesh_revision",
            "uv_revision",
            "elements",
            "element_count",
            "next_offset",
        ],
    );
    Spec {
        inputs: study_inputs(true),
        params,
        result,
        writes: if select {
            &["selection.json", "keel_result.json"]
        } else {
            &[]
        },
        preview: select,
    }
}

fn lock_spec() -> Spec {
    // An inspection accepts the same mesh, selection and constraints as the edit.
    let mut spec = spec("relax");
    spec.writes = &[];
    spec.params["required"] = json!([]);
    spec.params["description"] = json!(
        "Use the planned relax settings. No optimization, time budget or output files. Only violations needs a quality audit."
    );
    let fields = &mut spec.params["properties"];
    fields["charts"]["description"] =
        json!("Chart IDs, violations or selection, as in relax. Omit to inspect all charts.");
    let ids = json!({"type":"array","items":{"type":"integer","minimum":0,"maximum":i32::MAX},"minItems":1});
    fields["vertices"] = ids.clone();
    fields["vertices"]["description"] = json!(
        "Filter by zero-based mesh position IDs. Returns all matching solver vertices in scope."
    );
    fields["vertex_corners"] = ids;
    fields["vertex_corners"]["description"] =
        json!("Filter by any flat corner on a UV copy. Combined with vertices as a union.");
    fields["include_unselected"] = json!({"type":"boolean","default":false,"description":"Also list unselected vertices on charts touched by a saved selection. Explicit vertex filters always include matching unselected vertices."});
    fields["uv_revision"] = text();
    fields["offset"] = json!({"type":"integer","minimum":0,"maximum":3*MAX_TRIANGLES,"default":0});
    fields["limit"] = json!({"type":"integer","minimum":1,"maximum":16384,"default":128,"description":"Rows per page. Counts cover all matching vertices."});
    let row = object(
        json!({
            "chart_id":count(), "corner":count(), "corners":{"type":"array","items":count()},
            "vertex_ids":{"type":"array","items":count(),"description":"All mesh indices sharing this solver vertex."},
            "uv":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}},
            "weld_group":count(), "boundary":{"type":"boolean"},
            "selected":{"type":"boolean","description":"At least one occurrence belongs to the edit scope."},
            "state":{"enum":["fixed","soft","free"]},
            "reasons":{"type":"array","items":{"enum":["pinned_vertex","pinned_corner","outside_selection","explicit_seam","material_boundary","non_manifold_edge","fixed_boundary","fixed_boundary_chart"]},
                "description":"Every active hard lock. Empty for soft and free vertices."}
        }),
        &[
            "chart_id",
            "corner",
            "corners",
            "vertex_ids",
            "uv",
            "boundary",
            "selected",
            "state",
            "reasons",
        ],
    );
    spec.result = object(
        json!({
            "mesh_revision":text(), "uv_revision":text(), "space":{"enum":["local","normalized"]},
            "vertex_count":count(),"fixed_vertices":count(),"soft_vertices":count(),"free_vertices":count(),
            "reason_counts":{"type":"object","additionalProperties":count(),"description":"One vertex may have several lock reasons."},
            "vertices":{"type":"array","items":row,"description":"Ordered by chart ID and first flat corner."},
            "next_offset":{"type":["integer","null"],"description":"Use as offset for the next page. Null on the last page."}
        }),
        &[
            "mesh_revision",
            "uv_revision",
            "space",
            "vertex_count",
            "fixed_vertices",
            "soft_vertices",
            "free_vertices",
            "reason_counts",
            "vertices",
            "next_offset",
        ],
    );
    spec
}

fn edit_params() -> Value {
    let pair =
        json!({"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2,"default":[0,0]});
    let anchor = json!({"enum":["min","center","max"],"description":"Translate selected chart bounds to this common anchor. Requires multiple charts."});
    json!({
        "align":{"enum":["none","world_up","longest_edge","bounds","rectify"],"default":"none","description":"World +Y and quad rectification require a matching mesh. Longest boundary runs along +U."},
        "active_edge":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0,"maximum":MAX_VERTICES-1},"description":"Directed, zero-based original position IDs of a recovered quad side for strip or rectify."},
        "pixels_per_metre":{"type":"number","exclusiveMinimum":0,"default":256,"description":"Initial mapping density or target for normalize_density on existing UVs."},
        "normalize_density":{"type":"boolean","default":false,"description":"Uniform scale from measured 3D area before explicit scale. Requires mesh and pixel dimensions. Incompatible with trim."},
        "scale":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","exclusiveMinimum":0},"default":[1,1]},
        "flip_u":{"type":"boolean","default":false},"flip_v":{"type":"boolean","default":false},
        "rotate_deg":{"type":"number","default":0,"description":"Counterclockwise degrees about each bounds center after scale and flips."},
        "offset_px":pair,"offset_uv":pair,
        "trim_rect":{"type":"array","items":{"type":"number","minimum":0,"maximum":1},"minItems":4,"maxItems":4,"description":"Normalized [u0,v0,u1,v1], positive extent. Repeat axes must span 0 to 1."},
        "trim_axis":{"enum":["u","v"],"description":"Source longitudinal axis for tiled fits only. Defaults to u."},
        "trim_fit":{"enum":["fit","stretch","tile_u","tile_v"],"description":"Requires trim_rect. Defaults to fit."},
        "trim_inset_px":{"type":"number","minimum":0,"description":"Inset on clamped axes of trim_rect, default 0."},
        "stack":{"enum":["none","identical","mirrored"],"default":"none","description":"Stack matching requires multiple charts. Match complete congruent islands, preserving the first representative. Always validate unique atlas usage separately."},
        "align_u":anchor,"align_v":anchor,
        "snap_px":{"type":"number","minimum":1,"description":"Pixel grid step. Snap each chosen anchor or minimum by translation. Not available with trim."}
    })
}
fn edit_result() -> Value {
    json!({"triangles":count(),"uv_revision":text(),"recovered_quads":count(),"intentional_stacks":count(),"mirrored_charts":count(),
        "other_overlaps":{"type":"integer","minimum":0,"description":"Triangle overlap pairs after removing only copies matched by the current stack operation."}})
}
