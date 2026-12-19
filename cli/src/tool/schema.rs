use crate::agent::schema::{Spec, count, object, text};
use serde_json::{Value, json};
use uv_tools::{MAX_TRIANGLES, mapping::MAX_VERTICES};

pub fn describe(doc: &mut Value) {
    doc["features"] = json!(["file_jobs", "stdin", "corner_uvs", "uv_attachment", "cpu"]);
    doc["formats"] = json!(["triangulated_obj", "uv_charts_v1", "uv_handoff_export_v1"]);
    doc["limits"]["triangles"] = json!(MAX_TRIANGLES);
    doc["limits"]["vertices"] = json!(MAX_VERTICES);
    doc["limits"]["packing_charts"] = json!(65536);
    doc["limits"]["workers"] = json!(16);
}
fn resolution(min: u32, max: u32, default: &str) -> Value {
    json!({"type":"array","items":{"type":"integer","minimum":min,"maximum":max},
        "minItems":2,"maxItems":2,"description":default})
}
fn vector(default: [i32; 3]) -> Value {
    json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"default":default})
}
pub fn spec(op: &str) -> Spec {
    let mesh = json!({"type":"string","minLength":1,"description":"Triangulated OBJ in metres or uv_handoff_export.json"});
    let charts = json!({"type":"string","minLength":1,"description":"uv_charts v1 JSON, one chart ID per triangle, three corners per ID"});
    let workers = json!({"type":"integer","minimum":1,"maximum":16,"default":4});
    let channel = json!({"type":"string","minLength":1,"description":"UV name. Defaults to the stored name, otherwise uv0."});
    let angle = json!({"type":"number","minimum":0,"maximum":180,"default":65});
    let mode = json!({"enum":["auto","seams","planar","manual"],"default":"auto"});
    let mut inputs = object(json!({"mesh":mesh}), &["mesh"]);
    let mut writes: &'static [&'static str] = &[
        "charts.json",
        "uv_attachment.json if bound",
        "keel_result.json",
    ];
    let (params, result) = match op {
        "check" => {
            writes = &[];
            inputs = object(
                json!({"mesh":mesh,"charts":charts,
                "chart_ids":{"type":"string","minLength":1,"description":"Optional mesh sidecar, JSON array of nonnegative face IDs"}}),
                &[],
            );
            inputs["oneOf"] = json!([{"required":["mesh"]},{"required":["charts"]}]);
            inputs["dependentRequired"] = json!({"chart_ids":["mesh"]});
            (
                json!({"uv_channel":channel,"resolution_px":resolution(1,u32::MAX,"[width,height] in px. Stored size or 2048 square."),
                "padding_px":{"type":"number","minimum":0,"default":0},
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
            inputs = object(json!({"charts":charts}), &["charts"]);
            (
                json!({"uv_channel":channel,"resolution_px":resolution(32,32768,"[width,height] in px. Default 2048 square."),
              "padding_px":{"type":"integer","minimum":0,"maximum":16383,"default":4,"description":"Less than half the shorter edge"},
              "workers":workers,"seed":{"type":"integer","minimum":i32::MIN,"maximum":i32::MAX,"default":37},
              "max_attempts":{"type":"integer","minimum":0,"maximum":i32::MAX,"default":0,"description":"Zero uses the time budget"},
              "max_seconds":{"type":"number","exclusiveMinimum":0,"maximum":120,"default":5},
              "target_percent":{"type":"number","exclusiveMinimum":0,"maximum":100,"default":75},
              "rotation":{"enum":["auto","quarter","fixed"],"default":"auto"},"boxes_only":{"type":"boolean","default":false}}),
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
        "map" => {
            inputs["properties"]["seams"] = json!({"type":"string","minLength":1,"description":"JSON array of zero-based OBJ position index pairs"});
            let flag = json!({"type":"boolean","default":false});
            (
                json!({"mapping":{"enum":["unwrap","plane","faces","box","cylindrical","spherical","strip","edit"],"default":"unwrap"},
                "mode":mode,"hard_angle_deg":angle,"workers":workers,"uv_channel":channel,"source_channel":text(),
                "resolution_px":resolution(1,u32::MAX,"[width,height] in px. Default 2048 square."),
                "pixels_per_metre":{"type":"number","exclusiveMinimum":0,"default":256},
                "u_axis":vector([1,0,0]),"v_axis":vector([0,1,0]),"axis":vector([0,1,0]),"seam_direction":vector([-1,0,0]),
                "keep_index_seams":flag,"split_materials":flag,"use_input_uv_seams":flag,"align_world_up":flag}),
                object(
                    json!({"triangles":count(),"charts":count(),"uv_channel":text(),"applied_seams":count(),"self_overlaps":count()}),
                    &[
                        "triangles",
                        "charts",
                        "uv_channel",
                        "applied_seams",
                        "self_overlaps",
                    ],
                ),
            )
        }
        _ => unreachable!(),
    };
    Spec {
        inputs,
        params: object(params, &[]),
        result,
        writes,
        preview: false,
    }
}
