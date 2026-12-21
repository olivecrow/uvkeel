use super::*;

fn duplicates(d: &Temp) -> Value {
    fs::write(
        d.0.join("d.obj"),
        include_str!("../../../examples/agent/selection/duplicates.obj"),
    )
    .unwrap();
    job(json!({"mesh":"d.obj"}))
}

fn read(d: &Temp, path: &str) -> Value {
    serde_json::from_slice(&fs::read(d.0.join(path)).unwrap()).unwrap()
}

fn corners(result: &Value) -> Vec<usize> {
    result["elements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["corner"].as_u64().unwrap() as usize)
        .collect()
}

#[test]
fn duplicate_positions_reversed_edges_and_uv_stacks_are_distinct() {
    let d = Temp::new("duplicates");
    let mut j = duplicates(&d);
    for (field, values, by_mesh, by_xyz, by_uv) in [
        ("vertices", json!([0]), vec![0], vec![0, 7, 9], vec![0, 13]),
        (
            "edges",
            json!([[1, 0], [0, 1]]),
            vec![0],
            vec![0, 6],
            vec![0, 12],
        ),
        (
            "vertex_corners",
            json!([0, 0]),
            vec![0],
            vec![0, 7, 9],
            vec![0, 13],
        ),
        ("edge_corners", json!([0]), vec![0], vec![0, 6], vec![0, 12]),
    ] {
        for (mode, expect) in [
            ("mesh", by_mesh),
            ("position_3d", by_xyz),
            ("position_uv", by_uv),
        ] {
            j["params"] = json!({field:values,"match_by":mode});
            let shared = d.run("shared", &j, 0);
            assert_eq!(shared["artifacts"], json!([]));
            let r = &shared["result"];
            assert_eq!(corners(r), expect);
            assert_eq!(r["different_index_groups"], usize::from(mode != "mesh"));
            assert_eq!(r["cross_chart_groups"], r["different_index_groups"]);
            assert_eq!(r["seed_count"], 1);
            if mode != "mesh" {
                let other = &r["elements"][1];
                assert_eq!(other["seed"], false);
                assert_eq!(other["same_mesh"], false);
                if r["element"] == "edge" {
                    assert_eq!(other["reversed"], true);
                    if mode == "position_3d" {
                        assert_eq!(other["vertices"][0]["vertex_id"], 4);
                        assert_eq!(other["vertices"][1]["obj_vt"], 5);
                        assert_eq!(other["incidents"][0]["part"], "Return");
                        assert_eq!(other["incidents"][0]["material"], "Copper");
                    }
                }
            }
            let mut preview = j.clone();
            preview["dry_run"] = json!(true);
            assert_eq!(corners(&d.run("select", &preview, 0)["result"]), [0]);
            preview["params"]["include_shared"] = json!(true);
            assert_eq!(&d.run("select", &preview, 0)["result"], r);
        }
    }
    assert_eq!(fs::read_dir(&d.0).unwrap().count(), 1);
}

#[test]
fn edge_handles_deduplicate_incidents_and_save_all_pages() {
    let d = Temp::new("edge-pages");
    let mut j = duplicates(&d);
    j["params"] = json!({"edge_corners":[5,1,5]});
    let r = d.run("shared", &j, 0);
    let e = &r["result"]["elements"][0];
    assert_eq!(corners(&r["result"]), [1]);
    assert_eq!(e["reference_corner"], 5);
    assert_eq!(e["reversed"], true);
    assert_eq!(e["incidents"][0]["reversed"], false);
    assert_eq!(e["incidents"][1]["reversed"], true);
    assert_eq!(r["result"]["vertex_count"], 2);
    assert_eq!(r["result"]["corner_count"], 4);

    j["params"] = json!({"edge_corners":[0],"limit":1});
    let first = d.run("shared", &j, 0);
    assert_eq!(first["result"]["next_offset"], 1);
    assert_eq!(first["result"]["element_count"], 2);
    j["params"]["offset"] = json!(1);
    j["params"]["include_shared"] = json!(true);
    j["output_dir"] = json!("sel");
    let second = d.run("select", &j, 0);
    assert_eq!(corners(&second["result"]), [6]);
    assert_eq!(second["result"]["next_offset"], Value::Null);
    assert_eq!(second["artifacts"][0]["kind"], "uv_selection");
    let saved = read(&d, "sel/selection.json");
    assert_eq!(saved["mesh_revision"], first["result"]["mesh_revision"]);
    assert_eq!(saved["uv_revision"], first["result"]["uv_revision"]);
    assert_eq!(saved["element_corners"], json!([0, 6]));
    assert_eq!(saved["corners"], json!([0, 1, 3, 6, 7]));
    assert_eq!(d.run("select", &j, 2)["error"]["code"], "OUTPUT_EXISTS");
}

#[test]
fn ambiguous_source_edges_require_scope_when_expansion_is_off() {
    let d = Temp::new("scope");
    fs::write(
        d.0.join("panel.obj"),
        include_str!("../../../examples/agent/revision/panel.obj"),
    )
    .unwrap();
    fs::write(
        d.0.join("raw.json"),
        include_str!("../../../examples/agent/revision/raw.json"),
    )
    .unwrap();
    let mut j = job(json!({"mesh":"panel.obj","charts":"raw.json"}));
    for params in [json!({"vertices":[0]}), json!({"edges":[[0,1]]})] {
        j["params"] = params;
        let r = d.run("shared", &j, 0);
        assert_eq!(r["result"]["chart_ids"], json!([7, 91]));
        assert_eq!(r["result"]["seed_count"], 2);
        assert_eq!(r["result"]["shared_groups"], 1);
        assert_eq!(r["result"]["different_index_groups"], 0);
        let mut pick = j.clone();
        pick["dry_run"] = json!(true);
        assert_eq!(
            d.run("select", &pick, 2)["error"]["code"],
            "INVALID_SELECTION"
        );
        pick["params"]["chart_id"] = json!(7);
        assert_eq!(d.run("select", &pick, 0)["result"]["chart_ids"], json!([7]));
        pick["params"]["include_shared"] = json!(true);
        let both = d.run("select", &pick, 0);
        assert_eq!(both["result"]["chart_ids"], json!([7, 91]));
        assert_eq!(both["result"]["added_count"], 1);
        assert_eq!(both["result"]["elements"][1]["same_mesh"], true);
        assert!(
            both["result"]["elements"][1]["vertices"][0]
                .get("obj_vt")
                .is_none()
        );
    }
}

#[test]
fn relax_uses_only_selected_images_and_respects_pins() {
    let d = Temp::new("edit-selection");
    // Two independent panels share XYZ. Both have a misplaced interior UV.
    let panel = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0.5 0.5 0\nf -5 -4 -1\nf -4 -3 -1\nf -3 -2 -1\nf -2 -5 -1\n";
    fs::write(d.0.join("panels.obj"), panel.repeat(2)).unwrap();
    let mut raw: Value =
        serde_json::from_str(include_str!("../../../examples/agent/revision/raw.json")).unwrap();
    let input: Vec<[f64; 2]> = serde_json::from_value(raw["corners"].clone()).unwrap();
    let uv = input[..12].repeat(2);
    raw["chart_ids"] = json!([7, 7, 7, 7, 91, 91, 91, 91]);
    raw["corners"] = json!(uv);
    d.write("raw.json", &raw);
    let base = job(json!({"mesh":"panels.obj","charts":"raw.json"}));
    for (name, params, changes) in [
        ("boundary", json!({"edge_corners":[0]}), 0),
        ("single", json!({"vertices":[4]}), 4),
        ("both", json!({"vertices":[4],"include_shared":true}), 8),
        (
            "edges",
            json!({"edge_corners":[2],"include_shared":true}),
            8,
        ),
        (
            "pinned",
            json!({"edge_corners":[2],"include_shared":true}),
            4,
        ),
    ] {
        let mut j = base.clone();
        j["params"] = params;
        j["output_dir"] = json!(name);
        d.run("select", &j, 0);
        let mut edit = base.clone();
        edit["inputs"]["selection"] = json!(format!("{name}/selection.json"));
        edit["params"] = json!({"charts":"selection"});
        if name == "pinned" {
            edit["params"]["pinned_corners"] = json!([14]);
        }
        edit["output_dir"] = json!(format!("edit-{name}"));
        let r = d.run("relax", &edit, 0);
        assert_eq!(r["result"]["changed_corners"], changes);
        let after = read(&d, &format!("edit-{name}/charts.json"));
        assert_eq!(after["chart_ids"], raw["chart_ids"]);
        for (i, before) in uv.iter().enumerate() {
            let moved = after["corners"][i] != json!(before);
            assert_eq!(
                moved,
                i % 3 == 2 && (i < 12 || changes == 8) && changes != 0,
                "{name} corner {i}"
            );
        }
    }
    assert_eq!(read(&d, "raw.json"), raw);
    assert_eq!(
        fs::read_to_string(d.0.join("panels.obj")).unwrap(),
        panel.repeat(2)
    );
}

#[test]
fn stale_and_inconsistent_selections_fail_without_publishing() {
    let d = Temp::new("invalid-selection");
    let mut j = duplicates(&d);
    for params in [
        json!({}),
        json!({"edges":[]}),
        json!({"edges":[[0]]}),
        json!({"vertices":[0],"edges":[[0,1]]}),
        json!({"edge_corners":[15]}),
        json!({"vertices":[0,500]}),
        json!({"edges":[[0,3]]}),
        json!({"vertex_corners":[0],"chart_id":2}),
        json!({"edges":[[0,1]],"match_by":"near"}),
        json!({"vertices":[0],"include_shared":true}),
    ] {
        j["params"] = params;
        d.run("shared", &j, 2);
    }
    j["params"] = json!({"vertices":[0],"uv_revision":"wrong"});
    assert_eq!(d.run("shared", &j, 2)["error"]["code"], "STALE_UV");
    j["params"] = json!({"vertices":[0],"mesh_revision":"wrong"});
    assert_eq!(d.run("shared", &j, 2)["error"]["code"], "STALE_MESH");
    j["params"] = json!({"vertices":[1]});
    j["output_dir"] = json!("sel");
    d.run("select", &j, 0);
    let original = read(&d, "sel/selection.json");
    j["output_dir"] = json!("rejected");
    j["params"] = json!({"charts":"selection"});
    d.run("relax", &j, 2);
    j["inputs"]["selection"] = json!("candidate.json");
    for (key, value) in [
        ("corners", json!([1])),
        ("corners", json!([0, 1, 3])),
        ("element_corners", json!([3])),
        ("element_corners", json!([1, 1])),
        ("element_corners", json!([99])),
        ("element", json!("edge")),
    ] {
        let mut file = original.clone();
        file[key] = value;
        d.write("candidate.json", &file);
        assert_eq!(d.run("relax", &j, 2)["error"]["field"], "inputs.selection");
    }
    d.write("candidate.json", &original);
    j["params"]["charts"] = json!([0]);
    d.run("relax", &j, 2);
    j["params"]["charts"] = json!("selection");
    let mesh = fs::read_to_string(d.0.join("d.obj")).unwrap();
    for changed in [
        mesh.replacen("vt 0.1 0.1", "vt 0.12 0.1", 1),
        mesh.replacen("v 1 0 0", "v 1.1 0 0", 1),
    ] {
        fs::write(d.0.join("d.obj"), changed).unwrap();
        assert_eq!(d.run("relax", &j, 2)["error"]["code"], "STALE_SELECTION");
    }
    assert!(!d.0.join("rejected").exists());
}

#[test]
fn example_uses_the_authored_ids_for_lookup_and_selection() {
    let d = Temp::new("authored-ids");
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../examples/agent/selection");
    let folder = d.0.join("selection");
    fs::create_dir(&folder).unwrap();
    for name in [
        "duplicates.obj",
        "islands.json",
        "shared-edge.json",
        "select-edge.json",
    ] {
        fs::copy(source.join(name), folder.join(name)).unwrap();
    }
    let lookup = d.call(
        &[
            "shared",
            "--request",
            "selection/shared-edge.json",
            "--json",
        ],
        "",
        0,
    );
    let save = d.call(
        &[
            "select",
            "--request",
            "selection/select-edge.json",
            "--json",
        ],
        "",
        0,
    );
    for reply in [&lookup, &save] {
        assert_eq!(reply["result"]["chart_ids"], json!([17, 42]));
        assert_eq!(corners(&reply["result"]), vec![0, 6]);
    }
    let selected = read(&d, "out/selection/edge/selection.json");
    assert_eq!(selected["uv_revision"], lookup["result"]["uv_revision"]);
    assert_eq!(selected["element_corners"], json!([0, 6]));
}
