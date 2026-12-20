use super::*;
use uv_tools::mapping::{Align, Stack, StripFallback, TrimAxis, TrimFit};

pub(super) fn invalid(field: &str, message: &str) -> Failure {
    Failure::invalid("INVALID_REQUEST", message).at(format!("params.{field}"))
}

fn pair(p: &Value, key: &str, default: DVec2) -> DVec2 {
    p[key].as_array().map_or(default, |a| {
        DVec2::new(a[0].as_f64().unwrap(), a[1].as_f64().unwrap())
    })
}

// Schema validation already checked types, lengths, enum values and ranges.
pub(crate) fn edits(p: &Value, mut c: MapOptions) -> Result<MapOptions> {
    c.align = match p["align"].as_str() {
        Some("world_up") => Align::WorldUp,
        Some("longest_edge") => Align::LongestEdge,
        Some("bounds") => Align::Bounds,
        Some("rectify") => Align::Rectify,
        _ => Align::None,
    };
    c.stack = match p["stack"].as_str() {
        Some("identical") => Stack::Identical,
        Some("mirrored") => Stack::Mirrored,
        _ => Stack::None,
    };
    c.normalize_density = p["normalize_density"] == true;
    c.flip_u = p["flip_u"] == true;
    c.flip_v = p["flip_v"] == true;
    c.scale = pair(p, "scale", DVec2::ONE);
    c.rotate_deg = number(p, "rotate_deg", 0.);
    c.offset_uv = pair(p, "offset_uv", DVec2::ZERO);
    c.offset_px = pair(p, "offset_px", DVec2::ZERO);
    c.pixels_per_metre = number(p, "pixels_per_metre", 256.);
    c.trim_rect = p["trim_rect"]
        .as_array()
        .map(|r| std::array::from_fn(|i| r[i].as_f64().unwrap()));
    c.trim_axis = if p["trim_axis"] == "v" {
        TrimAxis::V
    } else {
        TrimAxis::U
    };
    c.trim_fit = match p["trim_fit"].as_str() {
        Some("tile_u") => TrimFit::TileU,
        Some("tile_v") => TrimFit::TileV,
        Some("stretch") => TrimFit::Stretch,
        _ => TrimFit::Fit,
    };
    c.trim_inset_px = number(p, "trim_inset_px", 0.);
    c.active_edge = p.get("active_edge").map(|_| {
        let [a, b] = size(p, "active_edge", [0, 0]);
        (a, b)
    });
    if let Some((a, b)) = c.active_edge
        && (a == b || (c.mapping != MapMode::Strip && c.align != Align::Rectify))
    {
        return Err(Failure::invalid(
            "INVALID_ACTIVE_EDGE",
            "Use two distinct position IDs on a recovered quad side for strip or rectify",
        )
        .at("params.active_edge"));
    }
    for key in ["trim_axis", "trim_fit", "trim_inset_px"] {
        if p.get(key).is_some() && c.trim_rect.is_none() {
            return Err(invalid(key, "Requires trim_rect"));
        }
    }
    if p.get("trim_axis").is_some() && !matches!(c.trim_fit, TrimFit::TileU | TrimFit::TileV) {
        return Err(invalid(
            "trim_axis",
            "Source repeat axis only applies to tile_u or tile_v",
        ));
    }
    if c.trim_rect.is_some() {
        if c.normalize_density {
            return Err(invalid(
                "normalize_density",
                "Trim fitting replaces density. Choose one.",
            ));
        }
        if placement(p).is_some() {
            return Err(invalid(
                "trim_rect",
                "Use separate jobs for trim fitting and grid or axis placement",
            ));
        }
    }
    if c.mapping == MapMode::Edit && p.get("pixels_per_metre").is_some() && !c.normalize_density {
        return Err(invalid(
            "pixels_per_metre",
            "Set normalize_density to apply a target density to existing UVs",
        ));
    }
    Ok(c)
}

pub(crate) fn check_count(p: &Value, c: &MapOptions, count: usize) -> Result<()> {
    if count < 2
        && (c.stack != Stack::None || p.get("align_u").is_some() || p.get("align_v").is_some())
    {
        return Err(
            bad("Stacking and shared axes require at least two movable charts").at("params"),
        );
    }
    Ok(())
}

pub(crate) fn placement(p: &Value) -> Option<mapping::Placement> {
    let axes = ["align_u", "align_v"].map(|k| match p[k].as_str() {
        Some("min") => Some(mapping::Anchor::Min),
        Some("max") => Some(mapping::Anchor::Max),
        Some("center") => Some(mapping::Anchor::Center),
        _ => None,
    });
    let snap_px = p["snap_px"].as_f64();
    (axes.iter().any(Option::is_some) || snap_px.is_some())
        .then_some(mapping::Placement { axes, snap_px })
}

pub(super) fn projection(p: &Value, c: MapOptions, has_uvs: bool) -> Result<MapOptions> {
    let mut c = edits(p, c)?;
    c.fallback = match p["fallback"].as_str() {
        Some("unwrap") => StripFallback::Unwrap,
        Some("faces") => StripFallback::Faces,
        _ => StripFallback::Reject,
    };
    c.tile_origin = axis(p, "tile_origin", DVec3::ZERO);
    c.radius = number(p, "radius", 0.);
    c.circumference_repeats = number(p, "circumference_repeats", 0.);
    let strip = c.mapping == MapMode::Strip;
    let unwrap = c.mapping == MapMode::Unwrap || (strip && c.fallback == StripFallback::Unwrap);
    let frame = matches!(c.mapping, MapMode::Plane | MapMode::Box);
    let polar = matches!(c.mapping, MapMode::Cylindrical | MapMode::Spherical);
    for (key, applies) in [
        ("u_axis", frame),
        ("v_axis", frame),
        ("axis", polar),
        ("seam_direction", polar),
        ("radius", polar),
        ("circumference_repeats", polar),
        (
            "tile_origin",
            frame
                || polar
                || c.mapping == MapMode::Faces
                || strip && c.fallback == StripFallback::Faces,
        ),
        ("fallback", strip),
        ("mode", unwrap),
        ("hard_angle_deg", unwrap && c.mode == UnwrapMode::Auto),
    ] {
        if !applies && p.get(key).is_some() {
            return Err(invalid(
                key,
                "Setting does not apply to this mapping, mode or fallback",
            ));
        }
    }
    if c.mapping == MapMode::Cylindrical && c.radius > 0. && c.circumference_repeats > 0. {
        return Err(invalid(
            "radius",
            "Cylinder repeats replace the radius-based circumference",
        ));
    }
    if frame || polar {
        let (a, b, key) = if polar {
            (c.axis, c.seam_direction, "seam_direction")
        } else {
            (c.u_axis, c.v_axis, "v_axis")
        };
        let valid = a
            .try_normalize()
            .zip(b.try_normalize())
            .is_some_and(|(a, b)| a.cross(b).length() > 1e-10);
        if !valid {
            return Err(invalid(
                key,
                "Projection axes must be nonzero, finite and nonparallel",
            ));
        }
    }
    if c.align_world_up && (!unwrap || c.align != Align::None) {
        return Err(invalid(
            "align_world_up",
            "Only for unwrap. For post-projection edits choose one align method.",
        ));
    }
    if c.mode == UnwrapMode::Manual && c.use_input_uv_seams {
        return Err(invalid(
            "use_input_uv_seams",
            "Manual mode uses explicit cuts. Omit automatic UV seam detection.",
        ));
    }
    if strip && c.align == Align::Rectify {
        return Err(invalid(
            "align",
            "Strip already constructs quad grids. Rectify existing UVs instead.",
        ));
    }
    if !has_uvs
        && (c.mapping == MapMode::Edit || c.mode == UnwrapMode::Seams || c.use_input_uv_seams)
    {
        return Err(bad("This mapping requires stored mesh UVs").at("inputs.mesh"));
    }
    Ok(c)
}
