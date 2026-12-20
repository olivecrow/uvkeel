//! Check the actual normalized Float32 representation before accepting a layout.
use super::PackOptions;
use crate::{
    check_cancel,
    error::Result,
    types::{Placement, UvChart},
    validation::{UvTriangle, ValidationOptions, validate_with_border},
};
use glam::DVec2;
use std::sync::atomic::AtomicBool;

pub(super) fn verify_float32_layout(
    charts: &[UvChart],
    placements: &[Placement],
    options: &PackOptions,
    border: f64,
    token: &AtomicBool,
) -> Result<Option<f64>> {
    let dimensions = DVec2::new(options.width as f64, options.height as f64);
    let mut triangles = Vec::with_capacity(charts.iter().map(|c| c.points.len() / 3).sum());
    for (id, (chart, placement)) in charts.iter().zip(placements).enumerate() {
        let origin = chart.points[0];
        for source in chart.points.chunks_exact(3) {
            if triangles.len() % 8192 == 0 {
                check_cancel(token)?
            }
            let points = std::array::from_fn(|i| {
                placement
                    .to_uv(source[i], origin, dimensions)
                    .as_vec2()
                    .as_dvec2()
                    * dimensions
            });
            let [a, b, c] = points;
            if (b - a).perp_dot(c - a).is_sign_negative()
                != (source[1] - source[0])
                    .perp_dot(source[2] - source[0])
                    .is_sign_negative()
            {
                return Ok(None);
            }
            triangles.push(UvTriangle {
                points,
                chart_id: id as i32,
            });
        }
    }
    let audit = validate_with_border(
        &triangles,
        &ValidationOptions {
            width: dimensions.x,
            height: dimensions.y,
            padding: options.padding as f64,
            max_examples: 0,
            ..Default::default()
        },
        border,
        None,
        token,
    )?;
    Ok(audit
        .is_valid()
        .then_some(audit.total_area * 100. / (dimensions.x * dimensions.y)))
}
