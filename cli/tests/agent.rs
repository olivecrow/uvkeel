//! Exercise the shipped process, including exit status, stdout framing and the filesystem.
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};

const EXE: &str = env!("CARGO_BIN_EXE_uvkeel");
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Temp {
    fn new(label: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("uvkeel v1 작업 {}-{label}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn write(&self, name: &str, value: &Value) {
        fs::write(self.0.join(name), value.to_string()).unwrap();
    }
    fn call(&self, args: &[&str], input: &str, code: i32) -> Value {
        let mut child = Command::new(EXE)
            .current_dir(&self.0)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let r = child.wait_with_output().unwrap();
        let s = String::from_utf8(r.stdout).unwrap();
        assert_eq!(
            r.status.code(),
            Some(code),
            "{args:?} {s} {}",
            String::from_utf8_lossy(&r.stderr)
        );
        assert!(s.ends_with('\n') && s.lines().count() == 1, "{s}");
        let mut v: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v["interface_version"], 1);
        assert_eq!(v["tool"], "uvkeel");
        if v.get("ok").is_some() {
            assert_eq!(v["ok"], matches!(code, 0 | 3));
            assert_eq!(v.get("error").is_some(), matches!(code, 1 | 2));
            if code == 3 {
                assert_eq!(v["passed"], false)
            }
            if matches!(code, 1 | 2) {
                assert!(v["passed"].is_null() && v["error"]["retryable"].is_boolean())
            }
        }
        v.as_object_mut().unwrap().remove("elapsed_ms");
        v
    }
    fn run(&self, op: &str, job: &Value, code: i32) -> Value {
        let v = self.call(&[op, "--request", "-", "--json"], &job.to_string(), code);
        assert_eq!(v["request_id"], job["request_id"]);
        v
    }
}
fn job(inputs: Value) -> Value {
    json!({"interface_version":1,"request_id":"test-1","inputs":inputs,"params":{}})
}

#[test]
fn discovery_and_errors_are_self_contained() {
    let d = Temp::new("contract");
    let desc = d.call(&["describe", "--json"], "", 0);
    assert_eq!(desc["release_tag"], json!(option_env!("KEEL_RELEASE_TAG")));
    for op in OPS {
        assert!(desc["operations"].as_array().unwrap().contains(&json!(op)));
        let v = d.call(&["describe", op, "--schema", "--json"], "", 0);
        assert_eq!(v["operation"], *op);
        for key in ["request_schema", "result_schema"] {
            assert_eq!(
                v[key]["$schema"],
                "https://json-schema.org/draft/2020-12/schema"
            )
        }
    }
    let args = ["check", "--request", "-", "--json"];
    for body in [
        "{",
        r#"{"request_id":"one","request_id":"two"}"#,
        r#"{"params":{"a":1,"a":2}}"#,
        "{} {}",
    ] {
        assert_eq!(d.call(&args, body, 2)["error"]["code"], "INVALID_JSON");
    }
    let mut j = job(json!({"mesh":"missing.obj"}));
    assert_eq!(
        d.run("unknown", &j, 2)["error"]["code"],
        "UNKNOWN_OPERATION"
    );
    assert_eq!(d.run("check", &j, 2)["error"]["code"], "INPUT_NOT_FOUND");
    j["interface_version"] = json!(99);
    assert_eq!(
        d.run("check", &j, 2)["error"]["code"],
        "UNSUPPORTED_VERSION"
    );
    j["interface_version"] = json!(1);
    j["params"]["typo"] = json!(true);
    assert_eq!(d.run("check", &j, 2)["error"]["field"], "params.typo");
    assert_eq!(fs::read_dir(&d.0).unwrap().count(), 0);
}

const OPS: &[&str] = &[
    "pack",
    "check",
    "map",
    "unwrap",
    "quality",
    "relax",
    "regions",
    "shared",
    "select",
    "vertex_locks",
    "overlay",
    "align",
];

#[path = "agent/align.rs"]
mod align;
#[path = "agent/overlay.rs"]
mod overlay;
#[path = "agent/revision.rs"]
mod revision;
#[path = "agent/selection.rs"]
mod selection;
#[path = "agent/vertex_locks.rs"]
mod vertex_locks;

#[test]
fn check_round_trip_and_incomplete_are_distinct() {
    let d = Temp::new("audit");
    let mut j = job(json!({"charts":"islands.json"}));
    j["params"] = json!({"padding_px":4});
    for (offsets, budget, code) in [
        (vec![0, 68], 100, 0),
        (vec![0, 66], 100, 3),
        (vec![0, 0, 0], 1, 1),
    ] {
        let points: Vec<_> = offsets
            .iter()
            .flat_map(|dx| {
                [(16, 16), (80, 16), (16, 80)]
                    .map(|(x, y)| [(x + dx) as f64 / 512., y as f64 / 512.])
            })
            .collect();
        let ids: Vec<_> = (0..offsets.len()).collect();
        d.write("islands.json",&json!({"schema_version":1,"kind":"uv_charts","space":"normalized","resolution_px":[512,512],"uv_channel":"uv0","chart_ids":ids,"corners":points}));
        j["params"]["budget"] = json!(budget);
        d.write("job.json", &j);
        let v = d.run("check", &j, code);
        assert_eq!(
            v,
            d.call(&["check", "--request", "job.json", "--json"], "", code)
        );
        match code {
            0 => assert_eq!(v["passed"], true),
            3 => {
                assert_eq!(v["result"]["padding_violations"], 1);
                assert_eq!(v["diagnostics"][0]["code"], "UV_PADDING")
            }
            _ => assert_eq!(v["error"]["code"], "CHECK_INCOMPLETE"),
        }
    }
}
#[test]
fn file_jobs_preserve_sources_and_indexed_seams() {
    let d = Temp::new("mesh");
    let obj = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3\nf -4 -2 -1\n";
    fs::write(d.0.join("mesh.obj"), obj).unwrap();
    let mut j = job(json!({"mesh":"mesh.obj"}));
    j["output_dir"] = json!("local");
    let v = d.run("unwrap", &j, 0);
    assert_eq!(v["result"]["charts"], 1);
    assert_eq!(d.run("unwrap", &j, 2)["error"]["code"], "OUTPUT_EXISTS");
    let mut pack = job(json!({"charts":"local/charts.json"}));
    d.run("check", &pack, 2);
    pack["output_dir"] = json!("atlas");
    pack["params"] = json!({"resolution_px":[512,256],"workers":1,"max_attempts":24});
    d.run("pack", &pack, 0);
    assert!(d.0.join("atlas/keel_result.json").is_file());
    assert!(!d.0.join("atlas/uv_attachment.json").exists());
    let check = job(json!({"charts":"atlas/charts.json"}));
    assert_eq!(d.run("check", &check, 0)["passed"], true);
    d.write("edges.json", &json!([[0, 2]]));
    j["inputs"]["seams"] = json!("edges.json");
    j["output_dir"] = json!("mapped");
    j["params"] = json!({"mode":"manual","resolution_px":[2048,1024],"align_world_up":true});
    let v = d.run("map", &j, 0);
    assert_eq!(v["result"]["applied_seams"], 1);
    assert_eq!(v["result"]["charts"], 2);
    assert_eq!(fs::read_to_string(d.0.join("mesh.obj")).unwrap(), obj);
    j["output_dir"] = json!("broken");
    d.write("edges.json", &json!([[0, 77]]));
    d.run("map", &j, 2);
    assert!(!d.0.join("broken").exists());
}
#[test]
fn obj_uses_face_uv_indices_and_rejects_unbound_names() {
    let d = Temp::new("obj");
    fs::write(d.0.join("mesh.obj"),"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 0.9 0.9\nvt 0.1 0.1\nvt 0.9 0.1\nvt 0.1 0.9\nf 1/2 2/3 3/1\nf 1/2 3/1 4/4\n").unwrap();
    let mut j = job(json!({"mesh":"mesh.obj"}));
    j["params"] = json!({"padding_px":4,"uv_channel":"uv0"});
    d.run("check", &j, 0);
    j["params"]["uv_channel"] = json!("bake_uv");
    assert_eq!(
        d.run("check", &j, 2)["error"]["code"],
        "UV_CHANNEL_MISMATCH"
    );
}

#[test]
fn attachment_preserves_provider_identity_and_rejects_stale_charts() {
    let d = Temp::new("binding");
    fs::write(
        d.0.join("tri.obj"),
        "v 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl oak\nf 1 2 3\n",
    )
    .unwrap();
    let corners:Vec<_>=(0..3).map(|i|json!({"corner":i,"vertex":i,"source_face":0,"source_corner":i,"material_slot":"oak"})).collect();
    d.write("corners.json", &json!({"corners":corners,"uv_channels":{}}));
    let mut source = json!({"schema_version":1,"kind":"uv_handoff_export","part_id":"panel","asset_id":"panel","variant":"low",
        "mesh_path":"tri.obj","corner_map_path":"corners.json","corner_count":3,"material_slots":["oak"],"feature_groups":[],
        "geometry_hash":"blake3:2630f315c841521e8e44ed81b01812247037863401bf64600a112a371ffacfcb",
        "topology_hash":"blake3:77d228a8d756a21656b55ecfbefcd8b3b274fcc5e6445e4e81844fbe9f064740"});
    d.write("export.json", &source);
    let mut j = job(json!({"mesh":"export.json"}));
    j["output_dir"] = json!("local");
    d.run("unwrap", &j, 0);
    let mut j = job(json!({"charts":"local/charts.json"}));
    j["params"] = json!({"uv_channel":"paint","resolution_px":[128,128],"preview_svg":true,
        "groups":[{"name":"panel","charts":[0],"rotation":"fixed"}]});
    j["output_dir"] = json!("packed");
    let packed = d.run("pack", &j, 0);
    assert_eq!(packed["artifacts"][1]["kind"], "uv_attachment");
    assert!(d.0.join("packed/layout.svg").exists());
    assert!(
        packed["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "layout.svg")
    );
    let mut edit = job(json!({"charts":"packed/charts.json"}));
    edit["params"] = json!({"offset_px":[1,0]});
    edit["output_dir"] = json!("aligned");
    let aligned = d.run("align", &edit, 0);
    let read =
        |path: &str| serde_json::from_slice::<Value>(&fs::read(d.0.join(path)).unwrap()).unwrap();
    let attachment = read("aligned/uv_attachment.json");
    assert_eq!(attachment["data"], read("aligned/charts.json")["corners"]);
    assert_eq!(attachment["source_geometry_hash"], source["geometry_hash"]);
    assert_eq!(attachment["corner_map"], json!([0, 1, 2]));
    assert_eq!(aligned["artifacts"][1]["kind"], "uv_attachment");
    let mut confirm = job(json!({"charts":"aligned/charts.json","texture":"tex.png"}));
    let att: Value =
        serde_json::from_slice(&fs::read(d.0.join("packed/uv_attachment.json")).unwrap()).unwrap();
    assert_eq!(att["corner_map"], json!([0, 1, 2]));
    assert_eq!(att["channel"], "paint");
    assert_eq!(att["source_geometry_hash"], source["geometry_hash"]);
    assert_eq!(att["source_topology_hash"], source["topology_hash"]);
    overlay::texture(&d, 128, 128, [7, 44, 19, 255]);
    confirm["output_dir"] = json!("aligned-preview");
    assert_eq!(
        d.run("overlay", &confirm, 0)["result"]["uv_revision"],
        aligned["result"]["uv_revision"]
    );
    let mut preview = job(json!({"charts":"packed/charts.json","texture":"tex.png"}));
    preview["output_dir"] = json!("review");
    let overlay = d.run("overlay", &preview, 0);
    assert_eq!(overlay["result"]["uv_channel"], "paint");
    let mut measure = job(json!({"mesh":"export.json","charts":"packed/charts.json"}));
    let quality = d.run("quality", &measure, 0);
    assert_eq!(quality["result"]["parts"][0]["name"], "panel");
    assert_eq!(quality["result"]["mesh_revision"], source["geometry_hash"]);
    let mut pick = measure.clone();
    pick["params"] = json!({"edge_corners":[2]});
    let shared = d.run("shared", &pick, 0);
    let face = &shared["result"]["elements"][0]["incidents"][0];
    assert_eq!(face["part"], "panel");
    assert_eq!(face["material"], "oak");
    assert_eq!(shared["result"]["mesh_revision"], source["geometry_hash"]);
    pick["output_dir"] = json!("handles");
    d.run("select", &pick, 0);
    pick["inputs"]["selection"] = json!("handles/selection.json");
    pick["params"] = json!({"charts":"selection"});
    pick["output_dir"] = json!("kept");
    d.run("relax", &pick, 0);
    let kept: Value =
        serde_json::from_slice(&fs::read(d.0.join("kept/uv_attachment.json")).unwrap()).unwrap();
    assert_eq!(kept, att);
    measure["inputs"]["reference_charts"] = json!("local/charts.json");
    measure["output_dir"] = json!("surface");
    d.run("regions", &measure, 0);
    let regions: Value =
        serde_json::from_slice(&fs::read(d.0.join("surface/regions.json")).unwrap()).unwrap();
    assert_eq!(
        overlay["result"]["uv_revision"],
        regions["packing_revision"]
    );
    assert_eq!(regions["source_part_id"], "panel");
    assert_eq!(regions["source_variant"], "low");
    assert_eq!(regions["charts"][0]["surfaces"][0]["material"], "oak");
    source["variant"] = json!("high");
    d.write("export.json", &source);
    preview["output_dir"] = json!("stale-preview");
    assert_eq!(
        d.run("overlay", &preview, 2)["error"]["code"],
        "STALE_HANDOFF"
    );
    j["output_dir"] = json!("stale");
    assert_eq!(d.run("pack", &j, 2)["error"]["code"], "STALE_HANDOFF");
    assert!(!d.0.join("stale").exists());
}

fn grouped(d: &Temp) -> Value {
    d.write(
        "raw.json",
        &json!({"schema_version":1,"kind":"uv_charts","space":"local",
       "chart_ids":[120,7,901],"weld_groups":[0,1,2,3,4,5,6,7,8],
       "corners":[[0,0],[4,0],[0,5],[1,1],[9,1],[1,7],[0,0],[2,0],[1,3]]}),
    );
    let mut j = job(json!({"charts":"raw.json"}));
    j["params"] = json!({"resolution_px":[256,128],"padding_px":5,"border_px":1,
        "preview_svg":true,"workers":1,"max_attempts":24,
        "groups":[{"name":"oak","charts":[7,120],"layout":"row","rotation":"fixed","align":"bottom",
                    "surface_area_m2":2,"keep_order":true},
                  {"name":"iron","charts":[901],"rotation":"auto","density_scale":0.7}]});
    j["output_dir"] = json!("out");
    j
}

#[test]
fn grouped_round_trip_file_and_stdin_have_matching_artifacts_and_audits() {
    let d = Temp::new("layout");
    let mut j = grouped(&d);
    let p = d.run("pack", &j, 0);
    assert_eq!(p["result"]["constraints_passed"], true);
    assert!(p["passed"].is_null());
    assert_eq!(d.run("pack", &j, 2)["error"]["code"], "OUTPUT_EXISTS");
    j["output_dir"] = json!("replay");
    d.write("job.json", &j);
    let file = d.call(&["pack", "--request", "job.json", "--json"], "", 0);
    let files: Vec<_> = file["artifacts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    assert!(files.contains(&"layout.svg") && files.contains(&"layout.json"));
    assert_eq!(files.len(), 4);
    assert!(file.to_string().len() < 1024);
    assert_eq!(file, p);
    for name in [
        "charts.json",
        "layout.json",
        "layout.svg",
        "keel_result.json",
    ] {
        assert_eq!(
            fs::read(d.0.join("out").join(name)).unwrap(),
            fs::read(d.0.join("replay").join(name)).unwrap()
        );
    }
    let read = |s: &str| serde_json::from_slice::<Value>(&fs::read(d.0.join(s)).unwrap()).unwrap();
    let layout = read("out/layout.json");
    assert_eq!(layout["groups"][0]["charts"][0]["chart"], 7);
    assert_eq!(layout["groups"][0]["rotated_charts"], 0);
    assert_eq!(
        layout["groups"][0]["pixels_per_metre"].as_f64().unwrap(),
        (layout["groups"][0]["area_px2"].as_f64().unwrap() / 2.).sqrt()
    );
    assert!(layout["groups"][1]["pixels_per_metre"].is_null());
    assert_eq!(
        read("out/keel_result.json")["artifacts"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let mut out = read("out/charts.json");
    assert_eq!(out["chart_ids"], json!([120, 7, 901]));
    assert_eq!(out["weld_groups"], read("raw.json")["weld_groups"]);
    assert!(out["corners"][0][0].as_f64() > out["corners"][3][0].as_f64());
    let mut check = job(json!({"charts":"out/charts.json","reference_charts":"raw.json"}));
    check["params"] = json!({"groups":j["params"]["groups"],"padding_px":5,"border_px":1});
    let pass = d.run("check", &check, 0);
    assert_eq!(pass["passed"], true);
    assert_eq!(pass["result"]["constraints_passed"], true);
    assert_eq!(pass["artifacts"], json!([]));
    check["params"]["groups"][0]["charts"] = json!([120, 7]);
    let fail = d.run("check", &check, 3);
    assert_eq!(fail["result"]["overlaps"], 0);
    assert_eq!(fail["result"]["alignment_violations"], 1);
    assert_eq!(fail["diagnostics"][0]["code"], "UV_ALIGNMENT");
    out["chart_ids"][0] = json!(119);
    d.write("changed.json", &out);
    check["inputs"]["charts"] = json!("changed.json");
    assert_eq!(d.run("check", &check, 2)["error"]["code"], "CHART_MISMATCH");
}

#[test]
fn bad_groups_never_publish_an_artifact() {
    let d = Temp::new("bad-layout");
    let mut j = grouped(&d);
    for g in [
        json!({"name":"a","charts":[7,7]}),
        json!({"name":"a","charts":[901],"rotation":"unsupported"}),
        json!({"name":"a","charts":[901],"gap_px":20}),
        json!({"name":"a","charts":[7],"layout":"grid"}),
        json!({"name":"a","charts":[7],"layout":"pinned"}),
        json!({"name":"a","charts":[120],"rotation_":true}),
        json!({"name":"a","charts":[901],"layout":"column","gap_px":2}),
        json!({"name":"a","charts":[4]}),
    ] {
        j["params"]["groups"] = json!([g]);
        let err = d.run("pack", &j, 2);
        assert!(
            err["error"]["field"]
                .as_str()
                .unwrap()
                .starts_with("params.groups[0]")
        );
        assert!(!d.0.join("out").exists());
    }
    j["params"]["groups"] = json!([{"name":"cluster","charts":[7,120],"layout":"preserve"}]);
    let err = d.run("pack", &j, 1);
    assert_eq!(err["error"]["code"], "NO_VALID_LAYOUT");
    assert_eq!(err["error"]["target"]["group"], "cluster");
    assert_ne!(
        err["error"]["target"]["chart"],
        err["error"]["target"]["other_chart"]
    );
    assert!(!d.0.join("out").exists());
    assert_eq!(fs::read_dir(&d.0).unwrap().count(), 1)
}

#[test]
fn pins_and_separate_border_are_checked_on_disk() {
    let d = Temp::new("pins");
    let original = json!({"schema_version":1,"kind":"uv_charts","space":"normalized","resolution_px":[64,128],
        "uv_channel":"paint","chart_ids":[9],"corners":[[0,0],[0.5,0],[0,0.5]]});
    d.write("source.json", &original);
    let mut j = job(json!({"charts":"source.json"}));
    j["params"] = json!({"resolution_px":[64,128],"border_px":0,"padding_px":4,
        "groups":[{"name":"frame","charts":[9],"layout":"pinned"}]});
    j["output_dir"] = json!("pins");
    assert_eq!(d.run("pack", &j, 0)["result"]["pinned_charts"], 1);
    let mut output: Value =
        serde_json::from_slice(&fs::read(d.0.join("pins/charts.json")).unwrap()).unwrap();
    assert_eq!(output["corners"][1][0], 0.5);
    let mut c = job(json!({"charts":"pins/charts.json","reference_charts":"source.json"}));
    c["params"] = j["params"].clone();
    d.run("check", &c, 0);
    for p in output["corners"].as_array_mut().unwrap() {
        p[0] = json!(p[0].as_f64().unwrap() + 0.125);
    }
    d.write("moved.json", &output);
    c["inputs"]["charts"] = json!("moved.json");
    let fail = d.run("check", &c, 3);
    assert_eq!(fail["result"]["outside"], 0);
    assert_eq!(fail["diagnostics"][0]["code"], "UV_PIN_MOVED");
    c["inputs"]
        .as_object_mut()
        .unwrap()
        .remove("reference_charts");
    assert_eq!(
        d.run("check", &c, 2)["error"]["field"],
        "inputs.reference_charts"
    );
    c["params"] = json!({"padding_px":4});
    assert_eq!(d.run("check", &c, 3)["result"]["outside"], 1);
}

#[test]
fn reusable_group_file_uses_the_same_schema_and_explicit_failures() {
    let d = Temp::new("groups-file");
    let mut request = grouped(&d);
    d.write("rules.json", &request["params"]["groups"]);
    request["inputs"]["groups"] = json!("rules.json");
    assert_eq!(
        d.run("pack", &request, 2)["error"]["field"],
        "inputs.groups"
    );
    request["params"].as_object_mut().unwrap().remove("groups");
    d.run("pack", &request, 0);
    let mut check = job(
        json!({"charts":"out/charts.json","reference_charts":"raw.json","groups":"rules.json"}),
    );
    check["params"] = json!({"padding_px":5,"border_px":1});
    assert_eq!(
        d.run("check", &check, 0)["result"]["constraints_passed"],
        true
    );
    d.write(
        "rules.json",
        &json!([{"name":"row","charts":[7,120],"layout":"row","gap_px":256}]),
    );
    request["output_dir"] = json!("impossible");
    let e = d.run("pack", &request, 1);
    assert_eq!(e["error"]["target"]["group"], "row");
    assert!(!d.0.join("impossible").exists());
    d.write(
        "rules.json",
        &json!([{"name":"a","charts":[7],"unknown":true}]),
    );
    assert_eq!(
        d.run("pack", &request, 2)["error"]["field"],
        "inputs.groups[0].unknown"
    );
    fs::write(
        d.0.join("rules.json"),
        r#"[{"name":"a","charts":[7],"charts":[120]}]"#,
    )
    .unwrap();
    assert_eq!(d.run("pack", &request, 2)["error"]["code"], "INVALID_JSON");
}

#[test]
fn placement_examples_keep_rotation_fixed_and_only_pin_the_requested_pair() {
    let d = Temp::new("placement");
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../examples/agent/placement");
    fs::create_dir(d.0.join("placement")).unwrap();
    for name in ["blocks", "free", "preserve", "pinned", "check"] {
        let file = format!("{name}.json");
        fs::copy(src.join(&file), d.0.join("placement").join(&file)).unwrap();
    }
    for layout in ["free", "preserve", "pinned"] {
        let path = format!("placement/{layout}.json");
        let response = d.call(&["pack", "--request", &path, "--json"], "", 0);
        let result = &response["result"];
        assert_eq!(result["constraints_passed"], true);
        assert_eq!(result["rotated_charts"], 0);
        assert_eq!(
            result["pinned_charts"],
            if layout == "pinned" { 2 } else { 0 }
        );
    }
    let audit = d.call(
        &["check", "--request", "placement/check.json", "--json"],
        "",
        0,
    );
    assert_eq!(audit["passed"], true);
    assert_eq!(audit["result"]["constraints_passed"], true);
    assert_eq!(audit["result"]["moved_pins"], 0);
}

#[test]
fn feature_guides_match_discovery_and_package_files() {
    let d = Temp::new("guides");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let info = d.call(&["describe", "--json"], "", 0);
    let list = d.call(&["describe", "--features", "--json"], "", 0);
    assert_eq!(info["documentation"]["index"], "docs/usage.md");
    assert_eq!(list["index"], info["documentation"]["index"]);
    let index = fs::read_to_string(root.join("docs/usage.md")).unwrap();
    let help = Command::new(EXE)
        .current_dir(&d.0)
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success());
    let help = String::from_utf8(help.stdout).unwrap();
    let mut ids = std::collections::HashSet::new();
    for guide in list["features"].as_array().unwrap() {
        let id = guide["name"].as_str().unwrap();
        assert!(ids.insert(id), "{id}");
        let doc = format!("docs/features/{id}.md");
        assert_eq!(guide["doc"], doc);
        let source = fs::read_to_string(root.join(doc)).unwrap();
        assert!(source.contains("](../usage.md)"));
        let summary = guide["description"].as_str().unwrap();
        assert!(!summary.trim().is_empty());
        assert!(
            index.lines().any(
                |line| line.contains(&format!("](features/{id}.md)")) && line.contains(summary)
            ),
            "Update the index summary for {id}"
        );
        let title = guide["title"].as_str().unwrap();
        assert!(!title.is_empty());
        assert_eq!(
            source.lines().next().unwrap().strip_prefix("# "),
            Some(title)
        );
        let kind = if info["operations"]
            .as_array()
            .unwrap()
            .contains(&guide["name"])
        {
            let schema = d.call(&["describe", id, "--schema", "--json"], "", 0);
            assert_eq!(schema["description"], summary);
            assert!(
                help.lines().any(|line| line
                    .trim()
                    .split_once(' ')
                    .is_some_and(|(op, description)| op == id && description.trim() == summary)),
                "Missing --help description for {id}"
            );
            "operation"
        } else if id == "describe" {
            "command"
        } else if matches!(id, "c_abi" | "rust") {
            "library"
        } else {
            "capability"
        };
        assert_eq!(guide["kind"], kind, "{id}");
        let feature = d.call(&["describe", "--feature", id, "--json"], "", 0);
        assert_eq!(feature["feature"], *guide);
        assert_eq!(feature["markdown"], source);
    }
    for key in [
        &info["operations"],
        &info["features"],
        &info["session"]["only"],
    ] {
        for entry in key.as_array().into_iter().flatten() {
            assert!(ids.contains(entry.as_str().unwrap()), "{entry}");
        }
    }
    let bad = d.call(&["describe", "--feature", "../README", "--json"], "", 2);
    assert_eq!(bad["error"]["code"], "UNKNOWN_FEATURE");
}
