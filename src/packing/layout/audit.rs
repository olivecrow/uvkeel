//! Recover transforms from the stored corners independently of the solver.
//! No placement records, grouping aliases or pack-side success flags are trusted.
use super::*;

#[derive(Default, Clone, Debug)]
pub struct ChartAudit {
    pub group: Option<usize>,
    pub rotation_deg: f64,
    pub scale: f64,
    pub area_px2: f64,
    pub rotated: bool,
    pub rotation_violation: bool,
    pub alignment_violation: bool,
    pub density_violation: bool,
    pub shape_violation: bool,
    pub pin_moved: bool,
}
impl ChartAudit {
    pub fn passed(&self) -> bool {
        !(self.rotation_violation
            || self.alignment_violation
            || self.density_violation
            || self.shape_violation
            || self.pin_moved)
    }
}

#[derive(Debug)]
pub struct LayoutAudit {
    pub charts: Vec<ChartAudit>,
    pub scale_px_per_unit: f64,
}

/// Check layout rules against an independent copy of the original charts.
/// `stored` contains destination pixels in the same chart and corner order.
/// Use `validate_with_border` separately for intersections and margins.
pub fn inspect_layout(
    source: &[UvChart],
    stored: &[UvChart],
    options: &PackOptions,
    border_px: i32,
    groups: &[PackGroup],
    token: &AtomicBool,
) -> LayoutResult<LayoutAudit> {
    check_options(source, options, border_px, token)?;
    if stored.len() != source.len()
        || source.iter().zip(stored).any(|(a, b)| {
            a.points.len() != b.points.len() || b.points.iter().any(|p| !p.is_finite())
        })
    {
        return Err(UvError::InvalidInput.into());
    }
    let plan = Plan::new(source, groups, options, border_px as f64, token)?;
    let dims = DVec2::new(options.width as f64, options.height as f64);
    // Include two rounded endpoints, the fitted rotation and the fitted scale.
    let tolerance = 12. * f32::EPSILON as f64 * dims.max_element();
    let mut checks = vec![ChartAudit::default(); source.len()];
    let mut rotations = vec![DVec2::X; source.len()];
    let mut spans = vec![0.; source.len()];
    let mut expected2 = 0.;
    let mut observed2 = 0.;
    for (i, check) in checks.iter_mut().enumerate() {
        check_cancel(token)?;
        check.group = plan.owners[i];
        let rule = check.group.map(|g| &groups[g]);
        let a = &source[i].points;
        let b = &stored[i].points;
        check.area_px2 = b
            .chunks_exact(3)
            .map(|t| (t[1] - t[0]).perp_dot(t[2] - t[0]).abs() * 0.5)
            .sum();
        let pinned = rule.is_some_and(|r| r.layout == GroupLayout::Pinned);
        let weight = source[i].weight * rule.map_or(1., |r| r.density_scale);
        if pinned {
            check.pin_moved = a
                .iter()
                .zip(b)
                .any(|(p, q)| (*p / dims).as_vec2().as_dvec2() * dims != *q);
        }
        let mut longest = 0.;
        let mut transform = DVec2::ZERO;
        for (&p, &q) in a.iter().zip(b) {
            let u = p - a[0];
            let v = q - b[0];
            let len2 = u.length_squared();
            if len2 > longest {
                longest = len2;
                transform = DVec2::new(u.x, -u.y).rotate(v) / len2;
            }
            if !pinned {
                expected2 += len2 * weight * weight;
                observed2 += v.length_squared();
            }
        }
        if !longest.is_finite() || longest <= 0. || !transform.is_finite() {
            return Err(LayoutError {
                group: check.group,
                chart: Some(i),
                ..UvError::DegenerateGeometry.into()
            });
        }
        check.scale = transform.length();
        check.rotation_deg = transform.y.atan2(transform.x).to_degrees();
        spans[i] = longest.sqrt() * check.scale;
        rotations[i] = transform.try_normalize().unwrap_or(DVec2::X);
        check.rotated = (rotations[i] - DVec2::X).length() * spans[i] > tolerance;
        check.rotation_violation = match rule.map_or(options.rotation, |g| g.rotation) {
            RotationMode::Fixed => check.rotated,
            RotationMode::Quarter => rotations[i].abs().min_element() * spans[i] > tolerance,
            RotationMode::Auto => false,
        };
        check.shape_violation = check.scale <= 0.
            || a.iter().zip(b).any(|(&p, &q)| {
                (transform.rotate(p - a[0]) - (q - b[0]))
                    .abs()
                    .max_element()
                    > tolerance
            });
        if let Some(cap) = rule.and_then(|r| r.max_scale) {
            check.density_violation = (check.scale - cap) * longest.sqrt() > tolerance;
        }
    }
    let scale = if expected2 > 0. {
        (observed2 / expected2).sqrt()
    } else {
        1.
    };
    if !scale.is_finite() {
        return Err(UvError::InvalidInput.into());
    }
    for unit in &plan.units {
        let first = unit.members[0].id;
        let pivot = unit
            .members
            .iter()
            .max_by(|a, b| spans[a.id].total_cmp(&spans[b.id]))
            .unwrap()
            .id;
        let rotation = match unit.rotation {
            RotationMode::Fixed => DVec2::X,
            RotationMode::Quarter => {
                let r = rotations[pivot];
                if r.x.abs() >= r.y.abs() {
                    DVec2::X * r.x.signum()
                } else {
                    DVec2::Y * r.y.signum()
                }
            }
            RotationMode::Auto => rotations[pivot],
        };
        let origins = unit.offsets(source, unit.gap / scale.max(f64::EPSILON));
        for (m, off) in unit.members.iter().zip(origins) {
            let i = m.id;
            let check = &mut checks[i];
            check.density_violation |=
                (check.scale / m.weight - scale).abs() * m.size.max_element() > tolerance;
            if unit.members.len() > 1 {
                let actual = stored[i].points[0] - stored[first].points[0];
                let expected = rotation.rotate(off) * scale;
                let angular_error = if unit.rotation == RotationMode::Auto {
                    tolerance * expected.length() / spans[pivot].max(tolerance)
                } else {
                    0.
                };
                check.alignment_violation = (expected - actual).abs().max_element()
                    > tolerance + angular_error
                    || (rotation - rotations[i]).length() * spans[i] > tolerance;
            }
        }
    }
    Ok(LayoutAudit {
        charts: checks,
        scale_px_per_unit: scale,
    })
}
