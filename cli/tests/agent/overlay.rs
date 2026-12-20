use super::*;
use std::io::BufReader;

fn load(d: &Temp, name: &str) -> Vec<u8> {
    let input = BufReader::new(fs::File::open(d.0.join(name)).unwrap());
    let mut decoder = png::Decoder::new(input);
    decoder.set_transformations(png::Transformations::ALPHA);
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(frame.color_type, png::ColorType::Rgba);
    pixels
}

pub(super) fn texture(d: &Temp, w: u32, h: u32, color: [u8; 4]) {
    let file = fs::File::create(d.0.join("tex.png")).unwrap();
    let mut encoder = png::Encoder::new(file, w, h);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&color.repeat((w * h) as usize))
        .unwrap();
    writer.finish().unwrap();
}

#[test]
fn example_preserves_every_unmarked_pixel_and_repeats_byte_for_byte() {
    let d = Temp::new("fabric");
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../examples/agent/overlay");
    fs::create_dir(d.0.join("jobs")).unwrap();
    let files = ["charts.json", "fabric.png", "cyan.json", "pink.json"];
    for f in files {
        fs::copy(src.join(f), d.0.join("jobs").join(f)).unwrap();
    }
    let run = |name| d.call(&["overlay", "--request", name, "--json"], "", 0);
    let cyan = run("jobs/cyan.json");
    let pink = run("jobs/pink.json");
    assert_eq!(cyan["result"]["resolution_px"], json!([512, 320]));
    assert_eq!(cyan["result"]["charts"], 2);
    assert_eq!(cyan["result"]["triangles"], 3);
    assert_eq!(cyan["result"]["outside_corners"], 0);
    assert!(cyan["passed"].is_null());
    assert_eq!(
        cyan["artifacts"][0],
        json!({"kind":"uv_overlay","path":"overlay.png"})
    );
    for key in ["uv_revision", "covered_pixels"] {
        assert_eq!(cyan["result"][key], pink["result"][key]);
    }
    let output = "out/overlay/cyan/overlay.png";
    let manifest: Value =
        serde_json::from_slice(&fs::read(d.0.join("out/overlay/cyan/keel_result.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["result"], cyan["result"]);
    assert_eq!(manifest["artifacts"].as_array().unwrap().len(), 1);
    assert_eq!(
        fs::read_dir(d.0.join("out/overlay/cyan")).unwrap().count(),
        2
    );
    let bg = load(&d, "jobs/fabric.png");
    let a = load(&d, output);
    let b = load(&d, "out/overlay/pink/overlay.png");
    assert_eq!(a.len(), 512 * 320 * 4);
    assert_eq!(a.len(), b.len());
    let mut covered = 0;
    for i in 0..512 * 320 {
        let (x, y) = (i % 512, i / 512);
        let px = 4 * i..4 * i + 4;
        let marked = a[px.clone()] != b[px.clone()];
        if marked {
            covered += 1;
            assert_ne!(a[px.clone()], bg[px.clone()]);
            assert_ne!(b[px.clone()], bg[px.clone()]);
        } else {
            assert_eq!(a[px.clone()], bg[px.clone()]);
        }
        // Exact texel-center footprint of the rectangular island, including
        // the corner joins. The diagonal between the two faces must be absent.
        if x < 304 {
            let expected = (31..289).contains(&x)
                && (39..281).contains(&y)
                && (!(33..287).contains(&x) || !(41..279).contains(&y));
            assert_eq!(marked, expected, "{x},{y}");
        }
    }
    assert_eq!(cyan["result"]["covered_pixels"], covered);
    let at = |x: usize, y: usize| 4 * (512 * y + x)..4 * (512 * y + x + 1);
    for (x, y) in [(32, 100), (320, 81), (470, 279)] {
        assert_eq!(&a[at(x, y)], &[0, 255, 255, 255]);
        assert_eq!(&b[at(x, y)], &[255, 53, 184, 255]);
    }
    assert_eq!(a[at(320, 45)], bg[at(320, 45)]); // would be marked with inverted V
    let mut j: Value = serde_json::from_slice(&fs::read(src.join("cyan.json")).unwrap()).unwrap();
    j["output_dir"] = json!("repeat");
    d.write("jobs/repeat.json", &j);
    run("jobs/repeat.json");
    assert_eq!(
        fs::read(d.0.join(output)).unwrap(),
        fs::read(d.0.join("jobs/repeat/overlay.png")).unwrap()
    );
    for f in files {
        assert_eq!(
            fs::read(src.join(f)).unwrap(),
            fs::read(d.0.join("jobs").join(f)).unwrap()
        );
    }
}

#[test]
fn obj_edges_use_indexed_uvs_and_apply_opacity_once() {
    let d = Temp::new("obj-overlay");
    let obj = b"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 1 1\nvt 0 1\nvt 0 0\nvt 1 0\nf 1/3 2/4 3/1\nf 1/3 3/1 4/2\n";
    fs::write(d.0.join("mesh.obj"), obj).unwrap();
    let bg = [33, 55, 77, 0];
    texture(&d, 32, 16, bg);
    let original = fs::read(d.0.join("tex.png")).unwrap();
    let mut j = job(json!({"mesh":"mesh.obj","texture":"tex.png"}));
    j["params"] = json!({"opacity":0.5,"line_color":"#FF0000","line_width_px":4});
    j["output_dir"] = json!("rim");
    assert_eq!(d.run("overlay", &j, 0)["result"]["charts"], 1);
    let a = load(&d, "rim/overlay.png");
    let at = |x: usize, y: usize| 4 * (32 * y + x)..4 * (32 * y + x + 1);
    for (x, y) in [(0, 0), (1, 9), (31, 15), (16, 14)] {
        assert_eq!(a[at(x, y)], [255, 0, 0, 128]);
    }
    assert_eq!(a[at(2, 9)], bg);
    assert_eq!(a[at(16, 7)], bg);
    j["params"]["edges"] = json!("all");
    j["output_dir"] = json!("wire");
    d.run("overlay", &j, 0);
    let wire = load(&d, "wire/overlay.png");
    assert_eq!(wire[at(16, 7)], [255, 0, 0, 128]);
    j["params"]["edges"] = json!("boundary");
    d.write("ids.json", &json!([7, 91]));
    j["inputs"]["chart_ids"] = json!("ids.json");
    j["output_dir"] = json!("split");
    assert_eq!(d.run("overlay", &j, 0)["result"]["charts"], 2);
    assert_eq!(load(&d, "split/overlay.png"), wire);
    assert_eq!(fs::read(d.0.join("mesh.obj")).unwrap(), obj);
    assert_eq!(fs::read(d.0.join("ids.json")).unwrap(), b"[7,91]");
    assert_eq!(fs::read(d.0.join("tex.png")).unwrap(), original);
}

#[test]
fn clipping_warns_without_wrapping_or_creating_false_borders() {
    let d = Temp::new("clipping");
    let bg = [20, 40, 60, 255];
    texture(&d, 32, 16, bg);
    let mut charts = json!({"schema_version":1,"kind":"uv_charts","space":"normalized","uv_channel":"uv0",
        "resolution_px":[32,16],"chart_ids":[4],"corners":[[-1,0.25],[2,0.25],[-1,-4]]});
    d.write("c.json", &charts);
    let mut j = job(json!({"charts":"c.json","texture":"tex.png"}));
    j["output_dir"] = json!("preview");
    j["params"] = json!({"opacity":0.5});
    let r = d.run("overlay", &j, 0);
    assert_eq!(r["diagnostics"][0]["code"], "UV_OUTSIDE");
    assert_eq!(r["result"]["outside_corners"], 3);
    assert_eq!(r["result"]["covered_pixels"], 64);
    for (i, p) in load(&d, "preview/overlay.png").chunks_exact(4).enumerate() {
        assert_eq!(
            p,
            if matches!(i / 32, 11 | 12) {
                [10, 148, 158, 255]
            } else {
                bg
            }
        );
    }
    j["output_dir"] = json!("empty");
    charts["corners"] = json!([[2, 0], [3, 1], [4, 0]]);
    d.write("c.json", &charts);
    assert_eq!(d.run("overlay", &j, 2)["error"]["code"], "NO_VISIBLE_EDGES");
    assert!(!d.0.join("empty").exists());
}

#[test]
fn invalid_jobs_leave_inputs_and_destinations_intact() {
    let d = Temp::new("invalid-overlay");
    texture(&d, 32, 16, [3, 4, 5, 6]);
    let png = fs::read(d.0.join("tex.png")).unwrap();
    fs::write(d.0.join("bad.png"), &png[..png.len() - 10]).unwrap();
    fs::write(d.0.join("rgb.jpg"), b"\xff\xd8\xff").unwrap();
    fs::write(d.0.join("no.obj"), b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    let mut charts = json!({"schema_version":1,"kind":"uv_charts","space":"normalized","uv_channel":"uv0",
        "resolution_px":[32,16],"chart_ids":[7],"corners":[[0,0],[1,0],[0,1]]});
    d.write("c.json", &charts);
    let mut j = job(json!({"charts":"c.json","texture":"tex.png"}));
    j["output_dir"] = json!("dst");
    let reject = |request: &Value, code: &str| {
        let v = d.run("overlay", request, 2);
        assert_eq!(v["error"]["code"], code, "{v}");
        assert!(!d.0.join("dst").exists());
        assert!(v["artifacts"].as_array().unwrap().is_empty());
    };
    for (key, value, code) in [
        ("line_color", json!("#12xx00"), "INVALID_REQUEST"),
        ("line_color", json!("#1122é9"), "INVALID_REQUEST"),
        ("line_width_px", json!(0), "INVALID_REQUEST"),
        ("line_width_px", json!(65), "INVALID_REQUEST"),
        ("opacity", json!(1.01), "INVALID_REQUEST"),
        ("opacity", json!(-1), "INVALID_REQUEST"),
        ("edges", json!("paint"), "INVALID_REQUEST"),
        ("uv_channel", json!("uv2"), "UV_CHANNEL_MISMATCH"),
        ("resolution_px", json!([64, 32]), "UNKNOWN_FIELD"),
    ] {
        let mut request = j.clone();
        request["params"][key] = value;
        reject(&request, code);
    }
    for path in ["tex.png", "c.json", "."] {
        let mut request = j.clone();
        request["output_dir"] = json!(path);
        reject(&request, "OUTPUT_EXISTS");
    }
    for (inputs, code) in [
        (json!({"charts":"c.json"}), "MISSING_FIELD"),
        (json!({"texture":"tex.png"}), "INVALID_REQUEST"),
        (
            json!({"texture":"tex.png","charts":"c.json","mesh":"no.obj"}),
            "INVALID_REQUEST",
        ),
        (
            json!({"texture":"tex.png","mesh":"no.obj"}),
            "INVALID_INPUT",
        ),
        (
            json!({"texture":"rgb.jpg","charts":"c.json"}),
            "UNSUPPORTED_TEXTURE",
        ),
        (
            json!({"texture":"bad.png","charts":"c.json"}),
            "INVALID_TEXTURE",
        ),
    ] {
        let mut request = j.clone();
        request["inputs"] = inputs;
        reject(&request, code);
    }
    assert_eq!(fs::read(d.0.join("tex.png")).unwrap(), png);
    assert_eq!(
        fs::read_to_string(d.0.join("c.json")).unwrap(),
        charts.to_string()
    );
    charts["resolution_px"] = json!([16, 32]);
    d.write("c.json", &charts);
    reject(&j, "RESOLUTION_MISMATCH");
    charts["space"] = json!("local");
    charts.as_object_mut().unwrap().remove("resolution_px");
    charts.as_object_mut().unwrap().remove("uv_channel");
    d.write("c.json", &charts);
    reject(&j, "INVALID_INPUT");
    charts["corners"] = json!([[0, 0]]);
    d.write("c.json", &charts);
    reject(&j, "INVALID_INPUT");
    assert!(
        fs::read_dir(&d.0)
            .unwrap()
            .all(|p| p.unwrap().file_type().unwrap().is_file())
    );
}

#[test]
fn split_welds_remain_visible_and_invalid_core_inputs_fail() {
    use std::sync::atomic::AtomicBool;
    use uv_tools::overlay::{Edges, edge_mask};
    let corners = [[0., 0.], [1., 0.], [1., 1.], [-0., 0.], [1., 1.], [0., 1.]];
    let ids = [91, 91];
    let token = AtomicBool::new(false);
    let mask = |welds| edge_mask(&corners, &ids, welds, [16, 16], 2, Edges::Boundary, &token);
    assert_eq!(mask(None).unwrap().unwrap()[8 * 16 + 7], 0);
    assert_eq!(
        mask(Some(&[0, 1, 2, 3, 2, 4])).unwrap().unwrap()[8 * 16 + 7],
        255
    );
    assert!(mask(Some(&[1])).is_err());
    for size in [[0, 1], [32768, 32768]] {
        assert!(edge_mask(&corners, &ids, None, size, 1, Edges::All, &token).is_err());
    }
    token.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(matches!(
        mask(None),
        Err(uv_tools::error::UvError::Cancelled)
    ));
}

#[test]
fn png_depth_and_animation_are_explicit_and_zero_opacity_preserves_samples() {
    let d = Temp::new("png-depth");
    let charts = json!({"schema_version":1,"kind":"uv_charts","space":"normalized","uv_channel":"uv0",
        "resolution_px":[2,1],"chart_ids":[7],"corners":[[0,0],[1,0],[0,1]]});
    d.write("c.json", &charts);
    let mut j = job(json!({"charts":"c.json","texture":"tex.png"}));
    j["output_dir"] = json!("dst");
    j["params"] = json!({"opacity":0});
    for (depth, animated) in [
        (png::BitDepth::Sixteen, false),
        (png::BitDepth::Eight, true),
        (png::BitDepth::Eight, false),
    ] {
        let file = fs::File::create(d.0.join("tex.png")).unwrap();
        let mut encoder = png::Encoder::new(file, 2, 1);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(depth);
        if animated {
            encoder.set_animated(1, 0).unwrap();
        }
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(if depth == png::BitDepth::Eight {
                &[42, 217]
            } else {
                &[42, 1, 217, 2]
            })
            .unwrap();
        writer.finish().unwrap();
        if animated || depth == png::BitDepth::Sixteen {
            assert_eq!(
                d.run("overlay", &j, 2)["error"]["code"],
                "UNSUPPORTED_TEXTURE"
            );
            assert!(!d.0.join("dst").exists());
        } else {
            d.run("overlay", &j, 0);
            assert_eq!(
                load(&d, "dst/overlay.png"),
                [42, 42, 42, 255, 217, 217, 217, 255]
            );
        }
    }
}
