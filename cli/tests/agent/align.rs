use super::*;

fn load(d: &Temp, path: &str) -> Value {
    serde_json::from_slice(&fs::read(d.0.join(path)).unwrap()).unwrap()
}
fn fixture(label: &str) -> Temp {
    let d = Temp::new(label);
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../examples/agent/align");
    fs::create_dir(d.0.join("align")).unwrap();
    for file in fs::read_dir(src).unwrap() {
        let file = file.unwrap();
        fs::copy(file.path(), d.0.join("align").join(file.file_name())).unwrap();
    }
    d
}
fn example(d: &Temp, op: &str, name: &str) -> (Value, Value) {
    let path = format!("align/{name}.json");
    let v = d.call(&[op, "--request", &path, "--json"], "", 0);
    let c = load(d, &format!("out/align/{name}/charts.json"));
    let r = &v["result"];
    assert_eq!(r["triangles"], 5);
    assert!(r["uv_revision"].as_str().unwrap().starts_with("blake3:"));
    (r.clone(), c)
}
fn pos(c: &Value, i: usize) -> [f64; 2] {
    std::array::from_fn(|k| c["corners"][i][k].as_f64().unwrap() * [320., 160.][k])
}
fn near(a: [f64; 2], b: [f64; 2]) {
    for i in 0..2 {
        assert!((a[i] - b[i]).abs() < 0.00002, "{a:?} vs {b:?}");
    }
}
fn align(params: Value, name: &str) -> Value {
    let mut j = job(json!({"charts":"align/charts.json"}));
    j["params"] = params;
    j["output_dir"] = json!(name);
    j
}

#[test]
fn grid_offsets_pins_and_revision_preserve_the_original_partition() {
    let d = fixture("grid");
    let src = load(&d, "align/charts.json");
    let (r, c) = example(&d, "align", "align");
    assert_eq!(r["changed_charts"], 1);
    assert_eq!(r["pinned_charts"], 1);
    assert_eq!(r["selected_charts"], 2);
    assert_ne!(r["previous_revision"], r["uv_revision"]);
    for key in [
        "chart_ids",
        "uv_channel",
        "resolution_px",
        "space",
        "weld_groups",
    ] {
        assert_eq!(src[key], c[key]);
    }
    for i in (0..6).chain(12..15) {
        assert_eq!(src["corners"][i], c["corners"][i]);
    }
    near(pos(&c, 6), [132., 20.]);
    near(pos(&c, 8), [192., 60.]);
    let (v, turned) = example(&d, "align", "transform");
    near(pos(&turned, 0), [80., 59.]);
    near(pos(&turned, 2), [40., 29.]);
    assert_eq!(v["mirrored_charts"], 1);
    for i in 6..15 {
        assert_eq!(src["corners"][i], turned["corners"][i]);
    }
    assert_eq!(src, load(&d, "align/charts.json"));
    let mut j = align(
        json!({"offset_px":[1,0],"uv_revision":r["previous_revision"]}),
        "stale",
    );
    j["inputs"]["charts"] = json!("out/align/align/charts.json");
    assert_eq!(d.run("align", &j, 2)["error"]["code"], "STALE_UV");
    j["params"]["uv_revision"] = r["uv_revision"].clone();
    assert_eq!(
        d.run("align", &j, 0)["result"]["previous_revision"],
        r["uv_revision"]
    );
}

#[test]
fn saved_uvs_use_the_mesh_only_when_required_and_share_map_edits() {
    let d = fixture("mesh-align");
    let (v, c) = example(&d, "align", "density");
    near(pos(&c, 6), [136., 89.]);
    near(pos(&c, 8), [184., 121.]);
    assert_eq!(v["changed_charts"], 1);
    let (v, c) = example(&d, "align", "rectify");
    assert_eq!(v["recovered_quads"], 1);
    assert_eq!(v["changed_charts"], 0);
    assert_eq!(c, load(&d, "align/charts.json"));
    let (m, c) = example(&d, "map", "map");
    assert_eq!(m["recovered_quads"], 2);
    assert_eq!(m["fallback_triangles"], 1);
    assert_eq!(m["intentional_stacks"], 0);
    assert!(m["other_overlaps"].as_u64().unwrap() > 0);
    near(pos(&c, 1), [60., 0.]);
    let mut j = job(json!({"mesh":"align/panels.obj"}));
    j["params"] = json!({"mapping":"strip","active_edge":[0,1],"fallback":"unwrap","pixels_per_metre":40,"resolution_px":[320,160]});
    j["output_dir"] = json!("vertical");
    d.run("map", &j, 0);
    let vertical = load(&d, "vertical/charts.json");
    let (a, b) = (pos(&vertical, 1), pos(&vertical, 2));
    near([b[0] - a[0], b[1] - a[1]], [40., 0.]);
    let (_, edit) = example(&d, "map", "edit");
    let a = align(json!({"align":"bounds","offset_px":[4,0]}), "same");
    d.run("align", &a, 0);
    assert_eq!(edit["corners"], load(&d, "same/charts.json")["corners"]);
    let (manual, _) = example(&d, "map", "manual");
    assert_eq!(manual["self_overlaps"], 0);
    let (_, trim) = example(&d, "align", "trim");
    near(pos(&trim, 0), [0., 2.]);
    near(pos(&trim, 2), [42., 30.]);
}

#[test]
fn world_up_uses_geometry_and_offsets_combine_in_rectangular_pixel_space() {
    let d = fixture("world-up");
    let src = load(&d, "align/charts.json");
    let j = align(json!({"charts":[7],"rotate_deg":90}), "sideways");
    d.run("align", &j, 0);
    let mut up = align(json!({"charts":[7],"align":"world_up"}), "upright");
    up["inputs"] =
        json!({"charts":"sideways/charts.json","mesh":"align/panels.obj","chart_ids":"ids.json"});
    d.write("ids.json", &json!([7, 7, 42, 42, 99]));
    assert_eq!(d.run("align", &up, 2)["error"]["code"], "CHART_MISMATCH");
    d.write("ids.json", &src["chart_ids"]);
    let r = d.run("align", &up, 0);
    let result = load(&d, "upright/charts.json");
    for i in 0..15 {
        near(pos(&result, i), pos(&src, i));
    }
    assert_eq!(r["result"]["changed_charts"], 1);
    up["output_dir"] = json!("stale");
    up["params"]["mesh_revision"] = json!("old");
    assert_eq!(d.run("align", &up, 2)["error"]["code"], "STALE_MESH");
    let mut m = job(json!({"mesh":"align/panels.obj"}));
    m["params"] = json!({"mapping":"edit","flip_v":true,"offset_px":[2,3],"offset_uv":[0.125,-0.125],"resolution_px":[320,160]});
    m["output_dir"] = json!("offset");
    assert_eq!(d.run("map", &m, 0)["result"]["mirrored_charts"], 3);
    let c = load(&d, "offset/charts.json");
    near(pos(&c, 0), [62., 43.]);
    near(pos(&c, 2), [122., 3.]);
    fs::write(d.0.join("flat.obj"), "v 0 0 0\nv 1 0 0\nv 0 0 1\nf 1 2 3\n").unwrap();
    m["inputs"]["mesh"] = json!("flat.obj");
    m["params"] = json!({"mapping":"faces","align":"world_up"});
    m["output_dir"] = json!("flat");
    assert_eq!(d.run("map", &m, 2)["error"]["code"], "DEGENERATE_GEOMETRY");
    assert!(!d.0.join("flat").exists());
}

#[test]
fn stack_intent_never_exempts_collisions_or_relaxes_check() {
    let d = fixture("stack-align");
    let (r, c) = example(&d, "align", "stack");
    assert_eq!(r["intentional_stacks"], 1);
    assert_eq!(r["other_overlaps"], 0);
    for i in 0..6 {
        assert_eq!(c["corners"][i], c["corners"][i + 6]);
    }
    let check = job(json!({"charts":"out/align/stack/charts.json"}));
    assert_eq!(d.run("check", &check, 3)["result"]["overlaps"], 2);
    for p in [
        json!({"charts":[42],"offset_px":[-110,-65]}),
        json!({"charts":[7,42],"stack":"identical","offset_px":[220,20]}),
        json!({"charts":[7,42],"align_u":"min","align_v":"min"}),
    ] {
        assert_eq!(
            d.run("align", &align(p, "collision"), 2)["error"]["code"],
            "UV_OVERLAP"
        );
        assert!(!d.0.join("collision").exists());
    }
    let flip = align(json!({"charts":[42],"flip_u":true}), "flip");
    d.run("align", &flip, 0);
    let mut j = align(json!({"stack":"mirrored","charts":[7,42]}), "matched");
    j["inputs"]["charts"] = json!("flip/charts.json");
    assert_eq!(d.run("align", &j, 0)["result"]["intentional_stacks"], 1);
    let mut j = job(json!({"mesh":"align/panels.obj"}));
    j["params"] = json!({"mapping":"edit","stack":"identical","resolution_px":[320,160]});
    j["output_dir"] = json!("map-stacked");
    let matched = d.run("map", &j, 0);
    assert_eq!(matched["result"]["intentional_stacks"], 1);
    assert_eq!(matched["result"]["other_overlaps"], 0);
}

#[test]
fn incompatible_options_fail_without_publishing() {
    let d = fixture("invalid-alignment");
    for (params, code) in [
        (json!({"align":"world_up"}), "MESH_REQUIRED"),
        (json!({"normalize_density":true}), "MESH_REQUIRED"),
        (json!({"align":"rectify"}), "MESH_REQUIRED"),
        (json!({"scale":[0,1]}), "INVALID_REQUEST"),
        (json!({"align":"unknown"}), "INVALID_REQUEST"),
        (json!({"snap_px":0}), "INVALID_REQUEST"),
        (
            json!({"rotate_deg":90,"charts":[91],"pinned_charts":[91]}),
            "INVALID_INPUT",
        ),
        (json!({"offset_px":[1,0],"charts":[7,7]}), "INVALID_INPUT"),
        (json!({"charts":[999],"flip_v":true}), "INVALID_INPUT"),
        (
            json!({"trim_rect":[0,0,0.5,1],"trim_fit":"tile_u"}),
            "TRIM_OUT_OF_BOUNDS",
        ),
        (
            json!({"trim_rect":[0,0,1,1],"trim_axis":"u"}),
            "INVALID_REQUEST",
        ),
        (json!({"flip_u":true,"trim_inset_px":4}), "INVALID_REQUEST"),
        (
            json!({"rotate_deg":90,"active_edge":[1,2]}),
            "INVALID_ACTIVE_EDGE",
        ),
        (json!({"offset_px":[1e20,0]}), "UV_PRECISION"),
        (json!({"scale":[1e-15,1]}), "UV_PRECISION"),
        (
            json!({"offset_px":[1,0],"resolution_px":[160,320]}),
            "INVALID_INPUT",
        ),
        (
            json!({"flip_u":true,"uv_channel":"other"}),
            "UV_CHANNEL_MISMATCH",
        ),
        (
            json!({"offset_px":[2,0],"charts":[7],"groups":[{"name":"locked","charts":[7,42],"layout":"preserve"}]}),
            "INVALID_GROUP",
        ),
    ] {
        let r = d.run("align", &align(params.clone(), "bad"), 2);
        assert_eq!(r["error"]["code"], code, "{params} {r}");
        assert!(!d.0.join("bad").exists());
    }
    for (params, code) in [
        (
            json!({"mapping":"strip","active_edge":[3,1]}),
            "INVALID_ACTIVE_EDGE",
        ),
        (
            json!({"mapping":"strip","active_edge":[3,999]}),
            "INVALID_ACTIVE_EDGE",
        ),
        (json!({"mapping":"strip"}), "STRIP_REJECTED"),
        (
            json!({"mapping":"edit","align":"rectify"}),
            "STRIP_REJECTED",
        ),
        (
            json!({"mapping":"plane","u_axis":[0,0,0]}),
            "INVALID_REQUEST",
        ),
        (
            json!({"mapping":"plane","u_axis":[0,1,0]}),
            "INVALID_REQUEST",
        ),
        (json!({"mapping":"faces","radius":1}), "INVALID_REQUEST"),
        (
            json!({"mapping":"edit","tile_origin":[1,2,3]}),
            "INVALID_REQUEST",
        ),
        (
            json!({"mapping":"spherical","axis":[1,0,0]}),
            "INVALID_REQUEST",
        ),
        (
            json!({"mapping":"cylindrical","circumference_repeats":3,"radius":2}),
            "INVALID_REQUEST",
        ),
        (
            json!({"mode":"manual","use_input_uv_seams":true}),
            "INVALID_REQUEST",
        ),
        (
            json!({"align":"bounds","align_world_up":true}),
            "INVALID_REQUEST",
        ),
        (
            json!({"mapping":"plane","fallback":"faces"}),
            "INVALID_REQUEST",
        ),
        (json!({"mapping":"edit","scale":[1,2,3]}), "INVALID_REQUEST"),
        (
            json!({"mapping":"edit","offset_uv":[1e10,0]}),
            "UV_PRECISION",
        ),
    ] {
        let mut j = job(json!({"mesh":"align/panels.obj"}));
        j["params"] = params;
        j["output_dir"] = json!("bad-map");
        assert_eq!(d.run("map", &j, 2)["error"]["code"], code, "{j}");
        assert!(!d.0.join("bad-map").exists());
    }
}

#[test]
fn placement_validates_chart_count_and_group_rotation_before_writing() {
    let d = fixture("edit-scope");
    fs::write(d.0.join("one.obj"), "v 0 0 0\nv 1 0 0\nv 1 1 0\nf 1 2 3\n").unwrap();
    for param in [json!({"align_v":"max"}), json!({"stack":"identical"})] {
        let mut a = align(param.clone(), "single");
        a["params"]["charts"] = json!([7]);
        assert_eq!(d.run("align", &a, 2)["error"]["code"], "INVALID_INPUT");
        let mut m = job(json!({"mesh":"one.obj"}));
        m["params"] = param;
        m["params"]["mapping"] = json!("plane");
        m["output_dir"] = json!("single");
        assert_eq!(d.run("map", &m, 2)["error"]["code"], "INVALID_INPUT");
    }
    let mut j = align(
        json!({"rotate_deg":45,"charts":[7],"groups":[{"name":"a","charts":[7],"rotation":"quarter"}]}),
        "turn",
    );
    assert_eq!(d.run("align", &j, 2)["error"]["code"], "INVALID_GROUP");
    j["params"]["rotate_deg"] = json!(90);
    d.run("align", &j, 0);
    j["output_dir"] = json!("invalid");
    j["params"]["groups"][0]["rotation"] = json!("fixed");
    assert_eq!(d.run("align", &j, 2)["error"]["code"], "INVALID_GROUP");
    j["params"]["groups"][0] =
        json!({"name":"b","charts":[91],"layout":"pinned","rotation":"auto"});
    assert_eq!(d.run("align", &j, 2)["error"]["code"], "INVALID_GROUP");
    j["params"]["groups"][0] = json!({"name":"c","charts":[7],"density_scale":2});
    assert_eq!(d.run("align", &j, 2)["error"]["code"], "UNKNOWN_FIELD");
    let groups = j["params"]
        .as_object_mut()
        .unwrap()
        .remove("groups")
        .unwrap();
    d.write("pack-only.json", &groups);
    j["inputs"]["groups"] = json!("pack-only.json");
    assert_eq!(d.run("align", &j, 2)["error"]["code"], "UNKNOWN_FIELD");
    assert!(!d.0.join("invalid").exists());
    let moved = align(
        json!({"offset_px":[0,5],"groups":[{"name":"rigid","charts":[42,7],"layout":"row"}],"pinned_charts":[91]}),
        "row",
    );
    d.run("align", &moved, 0);
    let c = load(&d, "row/charts.json");
    near(pos(&c, 0), [20., 25.]);
    near(pos(&c, 6), [130., 90.]);
}

#[test]
fn local_charts_are_never_assigned_a_texture_or_partition() {
    let d = fixture("local-align");
    let mut c = load(&d, "align/charts.json");
    c["space"] = json!("local");
    c.as_object_mut().unwrap().remove("resolution_px");
    c.as_object_mut().unwrap().remove("uv_channel");
    c["chart_ids"][0] = json!(i32::MAX);
    c["chart_ids"][1] = json!(i32::MAX);
    d.write("align/charts.json", &c);
    let j = align(
        json!({"charts":[i32::MAX],"align":"longest_edge","rotate_deg":25}),
        "local",
    );
    d.run("align", &j, 0);
    let saved = load(&d, "local/charts.json");
    assert!(saved.get("resolution_px").is_none());
    assert_eq!(saved["chart_ids"], c["chart_ids"]);
    assert_eq!(saved["weld_groups"], c["weld_groups"]);
    for i in 6..15 {
        assert_eq!(c["corners"][i], saved["corners"][i]);
    }
    d.run("align", &align(json!({"offset_px":[1,0]}), "no-pixels"), 2);
    c["corners"][5] = json!([0.24, 0.125]);
    d.write("align/charts.json", &c);
    assert_eq!(d.run("align", &j, 2)["error"]["code"], "OUTPUT_EXISTS");
    let mut folded = j;
    folded["output_dir"] = json!("folded");
    assert_eq!(d.run("align", &folded, 2)["error"]["code"], "UV_FOLD");
}

#[test]
fn polar_repeats_and_plane_origin_use_physical_units() {
    let d = fixture("polar-map");
    let mut j = job(json!({"mesh":"align/panels.obj"}));
    j["params"] = json!({"mapping":"plane","resolution_px":[320,160],"pixels_per_metre":40,"tile_origin":[-1,-0.5,0]});
    j["output_dir"] = json!("plane");
    d.run("map", &j, 0);
    near(pos(&load(&d, "plane/charts.json"), 0), [40., 20.]);
    fs::write(
        d.0.join("polar.obj"),
        "v -1 0 0\nv 0 0 1\nv -1 1 0\nf 1 2 3\n",
    )
    .unwrap();
    j["inputs"]["mesh"] = json!("polar.obj");
    for (name, setting, period) in [
        (
            "radius",
            json!({"radius":2}),
            std::f64::consts::TAU * 2. * 40.,
        ),
        ("turns", json!({"circumference_repeats":2}), 640.),
    ] {
        j["params"] = setting;
        j["params"]["mapping"] = json!("cylindrical");
        j["params"]["resolution_px"] = json!([320, 160]);
        j["params"]["pixels_per_metre"] = json!(40);
        j["output_dir"] = json!(name);
        d.run("map", &j, 0);
        let saved = load(&d, &format!("{name}/charts.json"));
        near(pos(&saved, 1), [period / 4., 0.]);
        near(pos(&saved, 2), [0., 40.]);
    }
}
