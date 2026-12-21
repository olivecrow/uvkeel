use super::*;

fn panel(d: &Temp) -> Value {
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
    serde_json::from_str(include_str!(
        "../../../examples/agent/revision/vertex-locks.json"
    ))
    .unwrap()
}
fn inspect(d: &Temp, request: &Value) -> Value {
    let mut reply = d.run("vertex_locks", request, 0);
    assert_eq!(reply["artifacts"], json!([]));
    assert!(reply["passed"].is_null());
    reply["result"].take()
}
fn load(d: &Temp, name: &str) -> Value {
    serde_json::from_slice(&fs::read(d.0.join(name)).unwrap()).unwrap()
}

#[test]
fn guide_lists_concurrent_locks_and_pages_by_first_corner_without_writes() {
    let d = Temp::new("lock-guide");
    let mut request = panel(&d);
    let result = inspect(&d, &request);
    assert_eq!(result["vertex_count"], 5);
    assert_eq!(result["fixed_vertices"], 4);
    assert_eq!(result["free_vertices"], 1);
    assert_eq!(result["soft_vertices"], 0);
    assert_eq!(
        result["reason_counts"],
        json!({"pinned_vertex":1,"fixed_boundary":4,"material_boundary":2})
    );
    assert_eq!(
        result["vertices"][0]["reasons"],
        json!(["pinned_vertex", "material_boundary", "fixed_boundary"])
    );
    assert_eq!(result["vertices"][0]["corners"], json!([0, 10]));
    assert_eq!(result["vertices"][2]["state"], "free");
    assert_eq!(result["vertices"][2]["corners"], json!([2, 5, 8, 11]));
    request["params"]["limit"] = json!(2);
    request["params"]["uv_revision"] = result["uv_revision"].clone();
    let mut all = Vec::new();
    loop {
        let page = inspect(&d, &request);
        assert_eq!(page["reason_counts"], result["reason_counts"]);
        assert_eq!(page["vertex_count"], 5);
        all.extend_from_slice(page["vertices"].as_array().unwrap());
        if page["next_offset"].is_null() {
            break;
        }
        assert_eq!(page["next_offset"], all.len());
        request["params"]["offset"] = page["next_offset"].clone();
    }
    assert_eq!(all, result["vertices"].as_array().unwrap().as_slice());
    request["params"]["offset"] = json!(5);
    assert_eq!(inspect(&d, &request)["vertices"], json!([]));
    assert_eq!(fs::read_dir(&d.0).unwrap().count(), 2);
    request["output_dir"] = json!("unwanted");
    assert_eq!(
        d.run("vertex_locks", &request, 2)["error"]["code"],
        "UNKNOWN_FIELD"
    );
    assert!(!d.0.join("unwanted").exists());
}

#[test]
fn guide_finds_locks_on_the_worst_face_by_any_incident_corner() {
    let d = Temp::new("lock-worst-face");
    let mut settings = panel(&d);
    let quality: Value = serde_json::from_str(include_str!(
        "../../../examples/agent/revision/quality.json"
    ))
    .unwrap();
    let report = d.run("quality", &quality, 3);
    let chart = &report["result"]["charts"][0];
    assert_eq!(chart["chart_id"], 7);
    let t = chart["axis_ratio"]["worst"]["triangle_id"]
        .as_u64()
        .unwrap();
    assert_eq!(t, 1);
    settings["params"]["vertex_corners"] = json!([3 * t, 3 * t + 1, 3 * t + 2]);
    let query: Value = serde_json::from_str(include_str!(
        "../../../examples/agent/revision/worst-face.json"
    ))
    .unwrap();
    assert_eq!(query["inputs"], settings["inputs"]);
    assert_eq!(query["params"], settings["params"]);
    let result = inspect(&d, &query);
    let rows = result["vertices"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let at = |corner: u64| {
        rows.iter()
            .find(|v| v["corners"].as_array().unwrap().contains(&json!(corner)))
            .unwrap()
    };
    assert_eq!(
        at(3)["reasons"],
        json!(["material_boundary", "fixed_boundary"])
    );
    assert_eq!(at(4)["reasons"], json!(["fixed_boundary"]));
    assert_eq!(at(5)["state"], "free");
    assert_eq!(at(5)["corner"], 2);
}

#[test]
fn filtering_a_copy_keeps_causes_from_other_incidents_and_separates_seam_sides() {
    let d = Temp::new("lock-copies");
    let mut j = panel(&d);
    d.write("cuts.json", &json!([[1, 0]]));
    j["inputs"]["seams"] = json!("cuts.json");
    j["params"] = json!({"vertices":[0],"pinned_corners":[10],"boundary":"free"});
    let result = inspect(&d, &j);
    assert_eq!(result["vertex_count"], 2);
    assert_eq!(result["vertices"][0]["chart_id"], 7);
    assert_eq!(
        result["vertices"][0]["reasons"],
        json!(["pinned_corner", "explicit_seam", "material_boundary"])
    );
    assert_eq!(result["vertices"][1]["chart_id"], 91);
    assert_eq!(
        result["vertices"][1]["reasons"],
        json!(["explicit_seam", "material_boundary"])
    );
    j["params"] =
        json!({"vertex_corners":[10,0],"lock_material_boundaries":false,"boundary":"soft"});
    let one = inspect(&d, &j);
    assert_eq!(one["vertex_count"], 1);
    assert_eq!(one["vertices"][0]["reasons"], json!(["explicit_seam"]));
    assert_eq!(one["soft_vertices"], 0);
    j["inputs"].as_object_mut().unwrap().remove("seams");
    j["params"] = json!({"vertices":[0],"lock_material_boundaries":false,"fixed_boundary_charts":[7],"boundary":"free"});
    let separate = inspect(&d, &j);
    assert_eq!(
        separate["vertices"][0]["reasons"],
        json!(["fixed_boundary_chart"])
    );
    assert_eq!(separate["vertices"][1]["state"], "free");
    j["params"]["soft_vertices"] = json!([0]);
    assert_eq!(inspect(&d, &j)["soft_vertices"], 2);
}

#[test]
fn saved_selection_has_an_endpoint_view_and_a_full_solver_view() {
    let d = Temp::new("lock-mask");
    let mut j = panel(&d);
    j["params"] = json!({"edges":[[0,1]],"include_shared":true});
    j["output_dir"] = json!("picked");
    d.run("select", &j, 0);
    j.as_object_mut().unwrap().remove("output_dir");
    j["inputs"]["selection"] = json!("picked/selection.json");
    j["params"] = json!({"charts":"selection","boundary":"free"});
    let r = inspect(&d, &j);
    assert_eq!(r["vertex_count"], 4);
    assert_eq!(r["reason_counts"], json!({"material_boundary":4}));
    j["params"]["vertex_corners"] = json!([8]);
    let outside = inspect(&d, &j);
    assert_eq!(outside["vertices"][0]["selected"], false);
    assert_eq!(
        outside["vertices"][0]["reasons"],
        json!(["outside_selection"])
    );
    j["params"]
        .as_object_mut()
        .unwrap()
        .remove("vertex_corners");
    j["params"]["include_unselected"] = json!(true);
    let all = inspect(&d, &j);
    assert_eq!(all["fixed_vertices"], 8);
    assert_eq!(
        all["reason_counts"],
        json!({"material_boundary":4,"outside_selection":4})
    );
    j["params"]
        .as_object_mut()
        .unwrap()
        .remove("include_unselected");
    j["output_dir"] = json!("edit");
    d.run("relax", &j, 0);
    let edit = load(&d, "edit/relax.json");
    assert_eq!(edit["changed_corners"], 0);
    for row in edit["charts"].as_array().unwrap() {
        let n = all["vertices"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["chart_id"] == row["chart_id"] && v["state"] == "fixed")
            .count();
        assert_eq!(row["fixed_vertices"], n);
        assert_eq!(row["reason"], "all_fixed");
    }
    j.as_object_mut().unwrap().remove("output_dir");
    let mut raw = load(&d, "raw.json");
    raw["corners"][0] = json!([0.01, 0.01]);
    d.write("raw.json", &raw);
    assert_eq!(
        d.run("vertex_locks", &j, 2)["error"]["code"],
        "STALE_SELECTION"
    );
}

#[test]
fn violation_scope_and_soft_vertices_match_the_edit() {
    let d = Temp::new("lock-violations");
    let mut j = panel(&d);
    j["params"] =
        json!({"charts":"violations","boundary":"soft","soft_vertices":[0],"pinned_corners":[8]});
    let r = inspect(&d, &j);
    assert_eq!(r["vertex_count"], 5);
    assert_eq!(r["fixed_vertices"], 3);
    assert_eq!(r["soft_vertices"], 2);
    assert_eq!(r["vertices"][2]["reasons"], json!(["pinned_corner"]));
    assert_eq!(r["vertices"][2]["corners"], json!([2, 5, 8, 11]));
    j["output_dir"] = json!("edit");
    d.run("relax", &j, 0);
    let edit = load(&d, "edit/relax.json");
    for k in ["fixed_vertices", "soft_vertices"] {
        assert_eq!(edit["charts"][0][k], r[k]);
    }
    j.as_object_mut().unwrap().remove("output_dir");
    j["params"]["max_axis_ratio"] = json!(5);
    let empty = inspect(&d, &j);
    assert_eq!(empty["vertex_count"], 0);
    assert_eq!(empty["vertices"], json!([]));
    assert!(empty["next_offset"].is_null());
}

#[test]
fn spot_queries_reject_bad_ids_and_stale_revisions() {
    let d = Temp::new("lock-guards");
    let mut j = panel(&d);
    for (params, code) in [
        (json!({"vertices":[6]}), "INVALID_INPUT"),
        (json!({"vertex_corners":[15]}), "INVALID_INPUT"),
        (json!({"vertices":[0,0]}), "INVALID_INPUT"),
        (json!({"charts":[9]}), "INVALID_INPUT"),
        (json!({"charts":"selection"}), "INVALID_INPUT"),
        (
            json!({"pinned_vertices":[1],"soft_vertices":[1]}),
            "INVALID_INPUT",
        ),
        (json!({"mesh_revision":"old"}), "STALE_MESH"),
        (json!({"uv_revision":"old"}), "STALE_UV"),
        (json!({"limit":0}), "INVALID_REQUEST"),
    ] {
        j["params"] = params;
        assert_eq!(d.run("vertex_locks", &j, 2)["error"]["code"], code);
    }
    j["params"] = json!({});
    j["inputs"].as_object_mut().unwrap().remove("mesh");
    assert_eq!(
        d.run("vertex_locks", &j, 2)["error"]["code"],
        "MISSING_FIELD"
    );
}

#[test]
fn identical_positions_do_not_pin_each_other_without_a_shared_solver_vertex() {
    let d = Temp::new("lock-duplicates");
    fs::write(
        d.0.join("split.obj"),
        include_str!("../../../examples/agent/selection/duplicates.obj"),
    )
    .unwrap();
    let mut j = job(json!({"mesh":"split.obj"}));
    j["params"] = json!({"vertices":[0,5,7],"pinned_vertices":[0],"boundary":"free"});
    let r = inspect(&d, &j);
    assert_eq!(r["vertex_count"], 3);
    assert_eq!(r["reason_counts"], json!({"pinned_vertex":1}));
    assert_eq!(r["free_vertices"], 2);
    assert!(
        r["vertices"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v["weld_group"].is_number())
    );
}

#[test]
fn a_welded_vertex_reports_unselected_occurrences_across_mesh_indices() {
    let d = Temp::new("lock-weld");
    fs::write(
        d.0.join("split.obj"),
        include_str!("../../../examples/agent/selection/duplicates.obj"),
    )
    .unwrap();
    d.write("local.json",&json!({
        "schema_version":1,"kind":"uv_charts","space":"local",
        "chart_ids":[17,17,17,53,81],
        "corners":[[0,0],[1,0],[0,1], [1,0],[1,1],[0,1], [1,0],[0,0],[0,-1], [0,0],[1,0],[0,1], [0,0],[1,0],[0,1]],
        "weld_groups":[0,1,2,1,3,2,1,0,6,7,8,9,10,11,12]
    }));
    let mut j = job(json!({"mesh":"split.obj","charts":"local.json"}));
    j["params"] = json!({"vertex_corners":[0]});
    j["output_dir"] = json!("one");
    d.run("select", &j, 0);
    j.as_object_mut().unwrap().remove("output_dir");
    j["inputs"]["selection"] = json!("one/selection.json");
    j["params"] = json!({"charts":"selection","boundary":"free"});
    let result = inspect(&d, &j);
    assert_eq!(result["vertex_count"], 1);
    let row = &result["vertices"][0];
    assert_eq!(row["vertex_ids"], json!([0, 5]));
    assert_eq!(row["corners"], json!([0, 7]));
    assert_eq!(row["selected"], true);
    assert_eq!(
        row["reasons"],
        json!(["outside_selection", "material_boundary"])
    );
    j["params"]["lock_material_boundaries"] = json!(false);
    assert_eq!(
        inspect(&d, &j)["vertices"][0]["reasons"],
        json!(["outside_selection"])
    );
    j["output_dir"] = json!("edit");
    d.run("relax", &j, 0);
    assert_eq!(
        load(&d, "edit/relax.json")["charts"][0]["reason"],
        "all_fixed"
    );
}
