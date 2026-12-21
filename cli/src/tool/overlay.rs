//! Read a texture and a stored atlas. Only publish an inspection copy.
use super::*;
use crate::agent::check_cancel;
use std::{
    collections::HashSet,
    fs::File,
    io::{BufRead, BufReader},
};
use uv_tools::overlay::{self, Edges};

fn texture_error(code: &str, message: impl ToString) -> Failure {
    Failure::invalid(code, message).at("inputs.texture")
}

fn read_texture(path: &Path) -> Result<([u32; 2], Vec<u8>)> {
    let invalid = |e| texture_error("INVALID_TEXTURE", e);
    let mut input = BufReader::new(File::open(path)?);
    if !input.fill_buf()?.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(texture_error(
            "UNSUPPORTED_TEXTURE",
            "Expected a PNG texture",
        ));
    }
    let mut decoder = png::Decoder::new(input);
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.ignore_checksums(false);
    decoder.set_transformations(png::Transformations::ALPHA);
    let info = decoder.read_header_info().map_err(invalid)?;
    let size = [info.width, info.height];
    if size.iter().any(|&s| s > overlay::MAX_SIDE)
        || size[0] as usize * size[1] as usize > overlay::MAX_PIXELS
    {
        return Err(texture_error(
            "TEXTURE_TOO_LARGE",
            "Texture exceeds the overlay pixel or side limit",
        ));
    }
    let mut reader = decoder.read_info().map_err(invalid)?;
    if reader.info().animation_control.is_some()
        || reader.info().bit_depth == png::BitDepth::Sixteen
    {
        return Err(texture_error(
            "UNSUPPORTED_TEXTURE",
            "Use a static PNG with at most 8 bits per channel",
        ));
    }
    let n = size[0] as usize * size[1] as usize;
    let mut rgba = vec![0; n * 4];
    let frame = reader.next_frame(&mut rgba).map_err(invalid)?;
    reader.finish().map_err(invalid)?;
    // ALPHA expands palette and tRNS. Spread gray values backwards in place.
    if frame.color_type == png::ColorType::GrayscaleAlpha {
        for i in (0..n).rev() {
            let (value, alpha) = (rgba[2 * i], rgba[2 * i + 1]);
            rgba[4 * i..][..4].copy_from_slice(&[value, value, value, alpha]);
        }
    }
    Ok((size, rgba))
}

fn write_png(path: &Path, [w, h]: [u32; 2], pixels: &[u8]) -> Result<()> {
    let error = |e| Failure::runtime("PNG_WRITE_FAILED", e);
    let mut encoder = png::Encoder::new(File::create_new(path)?, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(error)?;
    writer.write_image_data(pixels).map_err(error)?;
    writer.finish().map_err(error)
}

// Straight alpha source-over in stored sample space. Preserve hidden RGB
// exactly when there is no line, even for a fully transparent background.
fn composite(pixels: &mut [u8], mask: &[u8], color: [u8; 3], opacity: f64) -> Result<usize> {
    let mut covered = 0;
    for (i, (&coverage, dst)) in mask.iter().zip(pixels.chunks_exact_mut(4)).enumerate() {
        if i % 65536 == 0 {
            check_cancel()?;
        }
        if coverage == 0 {
            continue;
        }
        covered += 1;
        if opacity == 0. {
            continue;
        }
        let a = opacity * (f64::from(coverage) / 255.);
        let b = (1. - a) * f64::from(dst[3]) / 255.;
        for k in 0..3 {
            dst[k] = ((a * f64::from(color[k]) + b * f64::from(dst[k])) / (a + b)).round() as u8;
        }
        dst[3] = ((a + b) * 255.).round() as u8;
    }
    Ok(covered)
}

pub(super) fn run(job: &Job, dir: &Path) -> Result<Report> {
    let p = &job.params;
    let line_color = p["line_color"].as_str().unwrap_or("#00FFFF");
    let rgb = line_color
        .strip_prefix('#')
        .filter(|hex| hex.len() == 6 && hex.bytes().all(|v| v.is_ascii_hexdigit()))
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .ok_or_else(|| {
            Failure::invalid("INVALID_REQUEST", "Expected #RRGGBB").at("params.line_color")
        })?;
    let [_, r, g, b] = rgb.to_be_bytes();
    let width = integer(p, "line_width_px", 2) as u32;
    let opacity = number(p, "opacity", 1.);
    let edges = p["edges"].as_str().unwrap_or("boundary");
    let mode = if edges == "all" {
        Edges::All
    } else {
        Edges::Boundary
    };
    let (size, mut pixels) = read_texture(job.input("texture").unwrap())?;
    let charts = atlas::read_atlas(job, size, 0.)?;
    if charts.resolution_px != Some(size) {
        return Err(texture_error(
            "RESOLUTION_MISMATCH",
            format!(
                "PNG size {size:?} differs from charts {:?}. Use the matching texture.",
                charts.resolution_px.unwrap()
            ),
        ));
    }
    if charts
        .corners
        .iter()
        .flatten()
        .any(|v| v.abs() > overlay::MAX_ABS_UV)
    {
        return Err(bad("UV magnitude exceeds the overlay limit").at(
            if job.input("mesh").is_some() {
                "inputs.mesh"
            } else {
                "inputs.charts"
            },
        ));
    }
    let outside = charts
        .corners
        .iter()
        .filter(|pair| pair.iter().any(|v| !(0.0..=1.0).contains(v)))
        .count();
    let mask = overlay::edge_mask(
        &charts.corners,
        &charts.chart_ids,
        charts.weld_groups.as_deref(),
        size,
        width,
        mode,
        &CANCEL,
    )
    .map_err(native)?
    .ok_or_else(|| {
        Failure::runtime(
            "OVERLAY_INCOMPLETE",
            "Sample limit exceeded. Use fewer edges or narrower lines.",
        )
    })?;
    let covered = composite(&mut pixels, &mask, [r, g, b], opacity)?;
    if covered == 0 {
        return Err(Failure::invalid(
            "NO_VISIBLE_EDGES",
            "No UV edges intersect the texture tile",
        ));
    }
    let mut report = Report::new(json!({
        "uv_channel":charts.uv_channel, "uv_revision":history::revision(&charts),
        "resolution_px":size, "triangles":charts.chart_ids.len(),
        "charts":charts.chart_ids.iter().collect::<HashSet<_>>().len(),
        "outside_corners":outside, "covered_pixels":covered,
        "style":{"line_color":line_color,"line_width_px":width,"opacity":opacity,"edges":edges}
    }));
    if outside != 0 {
        report.diagnostics.push(json!({
            "code":"UV_OUTSIDE","severity":"warning","count":outside,
            "message":"Clipped UV edges to the 0–1 tile. No wrapping."
        }));
    }
    write_png(&dir.join("overlay.png"), size, &pixels)?;
    report.files.push(("uv_overlay", "overlay.png".into()));
    Ok(report)
}
