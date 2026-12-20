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

const OPS: &[&str] = &["pack", "check", "map", "unwrap"];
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
    j["params"] = json!({"uv_channel":"paint","resolution_px":[128,128]});
    j["output_dir"] = json!("packed");
    d.run("pack", &j, 0);
    let att: Value =
        serde_json::from_slice(&fs::read(d.0.join("packed/uv_attachment.json")).unwrap()).unwrap();
    assert_eq!(att["corner_map"], json!([0, 1, 2]));
    assert_eq!(att["channel"], "paint");
    assert_eq!(att["source_geometry_hash"], source["geometry_hash"]);
    assert_eq!(att["source_topology_hash"], source["topology_hash"]);
    source["variant"] = json!("high");
    d.write("export.json", &source);
    j["output_dir"] = json!("stale");
    assert_eq!(d.run("pack", &j, 2)["error"]["code"], "STALE_HANDOFF");
    assert!(!d.0.join("stale").exists());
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
    let mut ids = std::collections::HashSet::new();
    for guide in list["features"].as_array().unwrap() {
        let id = guide["name"].as_str().unwrap();
        assert!(ids.insert(id), "{id}");
        let doc = format!("docs/features/{id}.md");
        assert_eq!(guide["doc"], doc);
        let source = fs::read_to_string(root.join(doc)).unwrap();
        assert!(source.contains("](../usage.md)"));
        assert!(index.contains(&format!("](features/{id}.md)")));
        assert!(!guide["description"].as_str().unwrap().is_empty());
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
