use super::*;

fn coords(doc: &Value) -> Vec<[f64; 2]> {
    serde_json::from_value(doc["corners"].clone()).unwrap()
}
fn files(d: &Temp) {
    fs::write(
        d.0.join("p.obj"),
        include_str!("../../../examples/agent/revision/panel.obj"),
    )
    .unwrap();
    fs::write(
        d.0.join("raw.json"),
        include_str!("../../../examples/agent/revision/raw.json"),
    )
    .unwrap();
}
fn load(d: &Temp, path: &str) -> Value {
    serde_json::from_slice(&fs::read(d.0.join(path)).unwrap()).unwrap()
}
#[test]
fn flat_patch_coordinates_and_overlap_units_match_the_guides() {
    let d = Temp::new("patch-space");
    files(&d);
    let mut request = job(json!({"mesh":"p.obj"}));
    request["params"] = json!({"mode":"planar"});
    request["output_dir"] = json!("local");
    d.run("unwrap", &request, 0);
    let local = load(&d, "local/charts.json");
    assert_eq!(local["space"], "local");
    assert!(local.get("resolution_px").is_none());

    request["params"] = json!({"mapping":"faces","split_materials":true});
    request["output_dir"] = json!("faces");
    d.run("map", &request, 0);
    let normalized = load(&d, "faces/charts.json");
    assert_eq!(normalized["space"], "normalized");
    assert_eq!(normalized["resolution_px"], json!([2048, 2048]));

    request["params"] = json!({"mapping":"plane","v_axis":[0,0,1],"split_materials":true});
    request["output_dir"] = json!("edge-on");
    let mapped = d.run("map", &request, 0);
    assert_eq!(mapped["result"]["self_overlaps"], 2);
    let audit = job(json!({"mesh":"p.obj","charts":"edge-on/charts.json"}));
    let result = d.run("quality", &audit, 3);
    assert_eq!(result["result"]["overlaps"], 0);
    assert_eq!(result["result"]["summary"]["collapsed"], 5);
    assert!(result["result"]["summary"]["axis_ratio"].is_null());
}

#[test]
fn collapsed_area_and_flipped_distortion_have_distinct_counts() {
    let d = Temp::new("distortion-area");
    files(&d);
    let mut raw = load(&d, "raw.json");
    let corners = raw["corners"].as_array_mut().unwrap();
    // Collapse the 1 m² panel and mirror the 0.3 m² tab at half its height.
    corners[..12].fill(json!([0, 0]));
    corners[14] = json!([1, -0.3]);
    d.write("mixed.json", &raw);
    let request = job(json!({"mesh":"p.obj","charts":"mixed.json"}));
    let result = d.run("quality", &request, 3);
    let summary = &result["result"]["summary"];
    assert_eq!(summary["collapsed"], 4);
    assert_eq!(summary["flipped"], 1);
    let axis = &summary["axis_ratio"];
    assert!((axis["max"].as_f64().unwrap() - 2.).abs() < 1e-9);
    assert!((axis["over_percent"].as_f64().unwrap() - 100. * 0.3 / 1.3).abs() < 1e-9);
}

#[test]
fn measure_relax_recheck_pack_and_export_saved_regions() {
    let d = Temp::new("workflow");
    files(&d);
    let mut q = job(json!({"mesh":"p.obj","charts":"raw.json"}));
    let r = d.run("quality", &q, 3);
    let info = &r["result"];
    assert_eq!(info["problem_charts"], json!([7]));
    assert_eq!(info["overlaps"], 0);
    assert_eq!(info["materials"].as_array().unwrap().len(), 2);
    assert_eq!(info["parts"][0]["name"], "Front");
    assert_eq!(info["summary"]["axis_ratio"]["worst"]["chart_id"], 7);
    assert!(info["summary"]["axis_ratio"]["worst"]["position_m"].is_array());
    let mut edit = q.clone();
    edit["params"] = json!({"charts":[7],"mesh_revision":info["mesh_revision"],"iterations":64,"boundary":"fixed","pinned_vertices":[0]});
    edit["output_dir"] = json!("edit");
    let changed = d.run("relax", &edit, 0);
    assert_eq!(changed["result"]["changed_charts"], json!([7]));
    assert_eq!(changed["result"]["changed_corners"], 4);
    let input = load(&d, "raw.json");
    let revised = load(&d, "edit/charts.json");
    assert_eq!(input["chart_ids"], revised["chart_ids"]);
    assert_eq!(coords(&input)[12..], coords(&revised)[12..]);
    q["inputs"]["charts"] = json!("edit/charts.json");
    assert_eq!(d.run("quality", &q, 0)["passed"], true);
    let mut pack = job(json!({"charts":"edit/charts.json"}));
    pack["params"] =
        json!({"padding_px":4,"resolution_px":[256,128],"workers":1,"max_attempts":16});
    pack["output_dir"] = json!("packed");
    d.run("pack", &pack, 0);
    let mut check =
        job(json!({"charts":"packed/charts.json","reference_charts":"edit/charts.json"}));
    check["params"] = json!({"padding_px":4});
    assert_eq!(
        d.run("check", &check, 0)["result"]["constraints_passed"],
        true
    );
    check["inputs"]["mesh"] = json!("p.obj");
    check["output_dir"] = json!("export");
    d.run("regions", &check, 0);
    let regions = load(&d, "export/regions.json");
    assert_eq!(regions["mesh_revision"], info["mesh_revision"]);
    assert_eq!(regions["charts"][0]["neighbors"], json!([91]));
    assert_eq!(
        regions["charts"][0]["boundary_uv"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(regions["charts"][1]["surfaces"][0]["material"], "Iron");
    for c in regions["charts"].as_array().unwrap() {
        assert!(c["transform"]["max_error_px"].as_f64().unwrap() < 0.001);
        let sum: u64 = c["runs_px"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r[2].as_u64().unwrap() - r[1].as_u64().unwrap())
            .sum();
        assert_eq!(c["valid_texels"], sum);
    }
    check["inputs"]["reference_charts"] = json!("raw.json");
    check["output_dir"] = json!("bad");
    assert_eq!(
        d.run("regions", &check, 2)["error"]["code"],
        "CHART_MISMATCH"
    );
    assert!(!d.0.join("bad").exists());
}
#[test]
fn uv_only_quality_reports_no_surface_and_checks_fail_closed() {
    let d = Temp::new("quality-errors");
    files(&d);
    let mut q = job(json!({"charts":"raw.json"}));
    let result = d.run("quality", &q, 0);
    assert_eq!(result["result"]["surface_measured"], false);
    assert!(result["result"]["summary"].get("axis_ratio").is_none());
    q["params"] = json!({"max_axis_ratio":2});
    d.run("quality", &q, 2);
    q["inputs"]["mesh"] = json!("p.obj");
    q["params"] = json!({"budget":1});
    assert_eq!(d.run("quality", &q, 1)["error"]["code"], "CHECK_INCOMPLETE");
    q["params"] = json!({"mesh_revision":"wrong"});
    assert_eq!(d.run("quality", &q, 2)["error"]["code"], "STALE_MESH");
    d.write("ids.json", &json!([91, 7, 7, 7, 7]));
    q["inputs"]["chart_ids"] = json!("ids.json");
    q["params"] = json!({});
    assert_eq!(d.run("quality", &q, 2)["error"]["code"], "CHART_MISMATCH");
}
#[test]
fn user_constraints_survive_or_return_unchanged() {
    let d = Temp::new("edits-guards");
    files(&d);
    let mut edit = job(json!({"mesh":"p.obj","charts":"raw.json"}));
    edit["output_dir"] = json!("edit");
    for p in [
        json!({}),
        json!({"charts":[41]}),
        json!({"charts":[7,7]}),
        json!({"charts":[7],"pinned_corners":[15]}),
        json!({"charts":[7],"pinned_vertices":[0],"soft_vertices":[0]}),
    ] {
        edit["params"] = p;
        d.run("relax", &edit, 2);
    }
    d.write("seams.json", &json!([[0, 4]]));
    edit["inputs"]["seams"] = json!("seams.json");
    edit["params"] = json!({"charts":[7]});
    assert_eq!(d.run("relax", &edit, 0)["result"]["changed_corners"], 0);
    assert_eq!(
        coords(&load(&d, "raw.json")),
        coords(&load(&d, "edit/charts.json"))
    );
    edit["inputs"].as_object_mut().unwrap().remove("seams");
    edit["output_dir"] = json!("short");
    edit["params"] = json!({"charts":[7],"max_seconds":1e-12});
    let r = d.run("relax", &edit, 0);
    assert_eq!(r["result"]["time_limit_reached"], true);
    assert_eq!(r["result"]["changed_charts"], json!([]));
}
#[test]
fn incremental_pack_freezes_unaffected_uvs_and_explains_full_pack() {
    let d = Temp::new("reuse");
    files(&d);
    let mut pack = job(json!({"charts":"raw.json"}));
    pack["params"] =
        json!({"padding_px":4,"resolution_px":[256,128],"workers":1,"max_attempts":16});
    pack["output_dir"] = json!("a");
    d.run("pack", &pack, 0);
    let mut revised = load(&d, "raw.json");
    revised["corners"][2] = json!([0.52, 0.49]);
    for i in [5, 8, 11] {
        revised["corners"][i] = json!([0.52, 0.49])
    }
    d.write("rev.json", &revised);
    pack["inputs"] = json!({"charts":"rev.json","previous_charts":"a/charts.json","previous_reference":"raw.json"});
    pack["output_dir"] = json!("b");
    let r = d.run("pack", &pack, 0);
    assert_eq!(r["result"]["moved_charts"], 1);
    assert_eq!(r["result"]["reuse"], "stable");
    let changes = load(&d, "b/changes.json");
    assert_eq!(changes["changes"][0]["chart_id"], 7);
    assert!(changes["changes"][0]["clear_px"].is_array());
    assert!(changes["changes"][0]["rebake_px"].is_array());
    let a = load(&d, "a/charts.json");
    let b = load(&d, "b/charts.json");
    assert_eq!(
        a["corners"].as_array().unwrap()[12..],
        b["corners"].as_array().unwrap()[12..]
    );
    pack["params"]["resolution_px"] = json!([512, 256]);
    pack["output_dir"] = json!("c");
    let err = d.run("pack", &pack, 1);
    assert_eq!(err["error"]["code"], "FULL_REPACK_REQUIRED");
    assert!(!d.0.join("c").exists());
    pack["params"]["reuse"] = json!("occupancy");
    let r = d.run("pack", &pack, 0);
    assert_eq!(r["result"]["reuse"], "full");
    assert_eq!(r["result"]["reuse_reason"], "Resolution changed");
}

#[test]
fn automatic_selection_stops_at_the_limits_and_handles_no_matches() {
    let d = Temp::new("auto-edits");
    files(&d);
    let mut edit = job(json!({"mesh":"p.obj","charts":"raw.json"}));
    edit["params"] = json!({"charts":"violations","iterations":640,"stop_when_met":true});
    edit["output_dir"] = json!("a");
    let r = d.run("relax", &edit, 0);
    assert_eq!(r["result"]["changed_charts"], json!([7]));
    assert!(
        load(&d, "a/relax.json")["charts"][0]["iterations"]
            .as_u64()
            .unwrap()
            <= 128
    );
    edit["inputs"]["charts"] = json!("a/charts.json");
    edit["output_dir"] = json!("b");
    let r = d.run("relax", &edit, 0);
    assert_eq!(r["result"]["selected_charts"], 0);
    assert_eq!(load(&d, "a/charts.json"), load(&d, "b/charts.json"));
}

#[test]
fn quality_distinguishes_negative_islands_from_mixed_winding() {
    let d = Temp::new("winding");
    files(&d);
    let mut src = load(&d, "raw.json");
    let a = src["corners"].as_array_mut().unwrap();
    a.swap(0, 1);
    a.swap(12, 13);
    d.write("winding.json", &src);
    let q = job(json!({"charts":"winding.json"}));
    let r = d.run("quality", &q, 3);
    let a = &r["result"];
    assert_eq!(a["mirrored_charts"], 1);
    assert_eq!(a["mixed_winding_charts"], 1);
    assert_eq!(a["summary"]["flipped"], 2);
    assert_eq!(a["charts"][0]["winding"], "mixed");
    assert_eq!(a["charts"][1]["winding"], "negative");
}

#[test]
fn soft_edges_respect_material_boundaries_across_chart_ids() {
    let d = Temp::new("material-split");
    files(&d);
    let mut edit = job(json!({"mesh":"p.obj","charts":"raw.json"}));
    edit["params"] = json!({"charts":[7,91],"boundary":"soft"});
    edit["output_dir"] = json!("edit");
    d.run("relax", &edit, 0);
    let log = load(&d, "edit/relax.json");
    assert_eq!(log["charts"][0]["fixed_vertices"], 2);
    assert_eq!(log["charts"][1]["fixed_vertices"], 2);
    let old = coords(&load(&d, "raw.json"));
    let new = coords(&load(&d, "edit/charts.json"));
    for i in [0, 1, 3, 10, 12, 13] {
        assert_eq!(old[i], new[i])
    }
    edit["params"]["lock_material_boundaries"] = json!(false);
    edit["output_dir"] = json!("mobile");
    d.run("relax", &edit, 0);
    let log = load(&d, "mobile/relax.json");
    assert_eq!(log["charts"][0]["fixed_vertices"], 0);
    assert_eq!(log["charts"][1]["fixed_vertices"], 0);
}

#[test]
fn normalized_projections_are_independent_only_before_packing() {
    let d = Temp::new("projection");
    files(&d);
    let mut source = load(&d, "raw.json");
    source["space"] = json!("normalized");
    source["resolution_px"] = json!([128, 128]);
    source["uv_channel"] = json!("uv0");
    // The small second chart would intersect a different face after the edit.
    source["corners"][12] = json!([0.57, 0.45]);
    source["corners"][13] = json!([0.59, 0.45]);
    source["corners"][14] = json!([0.57, 0.47]);
    d.write("projected.json", &source);
    let mut edit = job(json!({"mesh":"p.obj","charts":"projected.json"}));
    edit["params"] = json!({"charts":[7]});
    edit["output_dir"] = json!("atlas");
    assert_eq!(d.run("relax", &edit, 0)["result"]["changed_corners"], 0);
    assert_eq!(
        load(&d, "atlas/relax.json")["charts"][0]["reason"],
        "atlas_overlap_guard"
    );
    assert_eq!(coords(&load(&d, "atlas/charts.json")), coords(&source));
    edit["params"]["independent_charts"] = json!(true);
    edit["output_dir"] = json!("local");
    assert_eq!(d.run("relax", &edit, 0)["result"]["changed_corners"], 4);
    assert_eq!(load(&d, "local/relax.json")["independent_charts"], true);
    let new = coords(&load(&d, "local/charts.json"));
    assert_eq!(new[12..], coords(&source)[12..]);
}

#[test]
fn one_atlas_collision_keeps_an_unrelated_safe_edit() {
    let d = Temp::new("selective-rollback");
    files(&d);
    let mut source = load(&d, "raw.json");
    source["space"] = json!("normalized");
    source["resolution_px"] = json!([256, 256]);
    source["uv_channel"] = json!("uv0");
    let mut uv = coords(&source);
    uv[12..].copy_from_slice(&[[0.57, 0.45], [0.59, 0.45], [0.57, 0.47]]);
    let other: Vec<_> = uv[..12].iter().map(|[x, y]| [x + 1.2, *y]).collect();
    uv.extend(other);
    for v in &mut uv {
        v[0] *= 0.4;
        v[1] *= 0.4;
    }
    source["corners"] = json!(uv);
    source["chart_ids"] = json!([7, 7, 7, 7, 91, 15, 15, 15, 15]);
    d.write("projected.json", &source);
    let obj = fs::read_to_string(d.0.join("p.obj")).unwrap();
    fs::write(
        d.0.join("p.obj"),
        format!("{obj}\nusemtl Oak\nf 1 2 5\nf 2 3 5\nf 3 4 5\nf 4 1 5\n"),
    )
    .unwrap();
    let mut edit = job(json!({"mesh":"p.obj","charts":"projected.json"}));
    edit["params"] = json!({"charts":[7,15]});
    edit["output_dir"] = json!("atlas");
    let report = d.run("relax", &edit, 0);
    assert_eq!(report["result"]["changed_charts"], json!([15]));
    assert_eq!(report["result"]["changed_corners"], 4);
    let new = coords(&load(&d, "atlas/charts.json"));
    assert_eq!(new[..15], uv[..15]);
    assert_ne!(new[15..], uv[15..]);
}

#[test]
fn regions_cover_every_chart_on_a_shared_edge_with_sparse_ids() {
    let d = Temp::new("shared-edge");
    fs::write(
        d.0.join("p.obj"),
        "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 -1 0\nv 0 0 1\nf 1 2 3\nf 2 1 4\nf 1 2 5\n",
    )
    .unwrap();
    let mut raw = json!({"schema_version":1,"kind":"uv_charts","space":"local","chart_ids":[19,410,5],
        "corners":[[0,0],[1,0],[0,1],[0,0],[1,0],[0,1],[0,0],[1,0],[0,1]]});
    d.write("raw.json", &raw);
    raw["space"] = json!("normalized");
    raw["uv_channel"] = json!("uv0");
    raw["resolution_px"] = json!([64, 64]);
    raw["corners"] = json!([
        [0, 0],
        [0.25, 0],
        [0, 0.25],
        [0.5, 0],
        [0.75, 0],
        [0.5, 0.25],
        [0, 0.5],
        [0.25, 0.5],
        [0, 0.75]
    ]);
    d.write("saved.json", &raw);
    let mut region =
        job(json!({"mesh":"p.obj","charts":"saved.json","reference_charts":"raw.json"}));
    region["output_dir"] = json!("regions");
    d.run("regions", &region, 0);
    let info = load(&d, "regions/regions.json");
    for c in info["charts"].as_array().unwrap() {
        let others: Vec<_> = [5, 19, 410]
            .into_iter()
            .filter(|&id| c["chart_id"] != id)
            .collect();
        assert_eq!(c["neighbors"], json!(others));
        assert_eq!(c["boundary_uv"].as_array().unwrap().len(), 3);
    }
}

#[test]
fn revision_example_carries_the_pack_margins_through_region_export() {
    let d = Temp::new("example-margins");
    let origin = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../examples/agent/revision");
    let copy = d.0.join("revision");
    fs::create_dir(&copy).unwrap();
    for name in [
        "panel.obj",
        "raw.json",
        "relax.json",
        "pack.json",
        "check.json",
        "regions.json",
        "reuse.json",
    ] {
        fs::copy(origin.join(name), copy.join(name)).unwrap();
    }
    d.call(
        &["relax", "--request", "revision/relax.json", "--json"],
        "",
        0,
    );
    let pack = load(&d, "revision/pack.json");
    let margins = &pack["params"];
    assert_eq!(margins["padding_px"], 4);
    assert_eq!(margins["border_px"], 2);
    for (op, name) in [
        ("pack", "pack"),
        ("check", "check"),
        ("regions", "regions"),
        ("pack", "reuse"),
    ] {
        let path = format!("revision/{name}.json");
        let request = load(&d, &path);
        for key in ["padding_px", "border_px"] {
            assert_eq!(request["params"][key], margins[key], "{name} {key}");
        }
        let response = d.call(&[op, "--request", &path, "--json"], "", 0);
        if op == "check" {
            assert_eq!(response["passed"], true);
        }
    }
    let regions = load(&d, "out/revision/regions/regions.json");
    assert_eq!(regions["padding_px"].as_f64(), Some(4.0));
    assert_eq!(regions["border_px"].as_f64(), Some(2.0));

    let mut with_size = load(&d, "revision/regions.json");
    with_size["params"]["resolution_px"] = margins["resolution_px"].clone();
    with_size["output_dir"] = json!("extra-size");
    d.write("revision/extra-size.json", &with_size);
    let failure = d.call(
        &["regions", "--request", "revision/extra-size.json", "--json"],
        "",
        2,
    );
    assert_eq!(failure["error"]["code"], "UNKNOWN_FIELD");
    assert_eq!(failure["error"]["field"], "params.resolution_px");
    assert!(!copy.join("extra-size").exists());

    // Each export validates its own margins. Omitting the smaller border here
    // would require four pixels at the edge of a tile packed with two.
    let mut omitted = load(&d, "revision/regions.json");
    omitted["params"]
        .as_object_mut()
        .unwrap()
        .remove("border_px");
    omitted["output_dir"] = json!("missing-border");
    d.write("revision/incomplete.json", &omitted);
    let failure = d.call(
        &["regions", "--request", "revision/incomplete.json", "--json"],
        "",
        2,
    );
    assert_eq!(failure["error"]["field"], "inputs.charts");
    assert!(!copy.join("missing-border").exists());
}
