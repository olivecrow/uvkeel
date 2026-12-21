//! Stable revisions. Try the old similarities before searching at the old
//! common density. Every proposal is audited against the original group rules.
use super::*;

#[derive(Clone, Copy)]
pub struct Previous<'a> {
    pub reference: &'a UvChart,
    pub stored: &'a UvChart,
    pub changed: bool,
}
pub struct StableLayout {
    pub stored: Vec<UvChart>,
    pub fill_percent: f64,
    pub attempts: usize,
}

/// Fit a proper similarity in pixel space by least squares. The origin is the
/// first source point, as in Placement::transform_point.
pub fn fit_similarity(a: &[DVec2], b: &[DVec2]) -> Option<Placement> {
    if a.len() != b.len() || a.is_empty() {
        return None;
    }
    let center = |v: &[DVec2]| v.iter().copied().sum::<DVec2>() / v.len() as f64;
    let (x, y) = (center(a), center(b));
    let mut scale = 0.;
    let mut rot = DVec2::ZERO;
    for (&p, &q) in a.iter().zip(b) {
        let u = p - x;
        let v = q - y;
        scale += u.length_squared();
        rot += DVec2::new(u.dot(v), u.perp_dot(v));
    }
    let scaled_rot = rot / scale;
    let offset = y + scaled_rot.rotate(a[0] - x);
    (scaled_rot.is_finite() && offset.is_finite() && scaled_rot.length_squared() > 0.)
        .then_some(Placement { scaled_rot, offset })
}

fn needs_full(detail: &'static str) -> LayoutError {
    LayoutError {
        detail,
        ..UvError::NoValidLayout.into()
    }
}

/// 'previous' is indexed like the new source. None denotes a newly added chart.
/// All chart coordinates are in local units (source) or pixels (stored).
pub fn reuse_layout(
    source: &[UvChart],
    previous: &[Option<Previous<'_>>],
    options: &PackOptions,
    border_px: i32,
    groups: &[PackGroup],
    token: &AtomicBool,
) -> LayoutResult<StableLayout> {
    let start = Instant::now();
    check_options(source, options, border_px, token)?;
    if source.len() != previous.len() {
        return Err(UvError::InvalidInput.into());
    }
    let plan = Plan::new(source, groups, options, border_px as f64, token)?;
    let size = DVec2::new(options.width as f64, options.height as f64);
    let rounded = |p: DVec2| (p / size).as_vec2().as_dvec2() * size;
    let mut scales = vec![];
    let mut locked = vec![];
    let mut seed = Vec::with_capacity(source.len());
    let mut complete = true;
    for (i, c) in source.iter().enumerate() {
        let group = plan.owners[i].map(|g| &groups[g]);
        let pinned = group.is_some_and(|g| g.layout == GroupLayout::Pinned);
        if pinned {
            seed.push(UvChart {
                points: c.points.iter().map(|&p| rounded(p)).collect(),
                weight: 1.,
            });
            locked.push(i);
            continue;
        }
        let Some(prior) = previous[i] else {
            complete = false;
            seed.push(c.clone());
            continue;
        };
        let a = &prior.reference.points;
        let b = &prior.stored.points;
        let Some(fit) = fit_similarity(a, b) else {
            return Err(needs_full("Cannot recover the previous chart transform"));
        };
        let tol = 12. * f32::EPSILON as f64 * size.max_element();
        if a.iter()
            .zip(b)
            .any(|(&p, &q)| fit.transform_point(p, a[0]).distance(q) > tol)
        {
            return Err(needs_full(
                "Previous coordinates do not match the supplied pre-pack charts",
            ));
        }
        scales.push(fit.scaled_rot.length() / (c.weight * group.map_or(1., |g| g.density_scale)));
        if b.iter().any(|&p| rounded(p) != p) {
            return Err(needs_full(
                "Previous coordinates must be normalized Float32",
            ));
        }
        if !prior.changed && c.points == *a {
            locked.push(i);
            seed.push(prior.stored.clone());
        } else {
            // A moved interior vertex must not translate a stationary outline.
            // Preserve exact stored corners when the reference bounds still match.
            let (lo, hi) = bounds(a);
            let (next_lo, next_hi) = bounds(&c.points);
            let shift = ((lo - next_lo) + (hi - next_hi)) * 0.5;
            // Repeated corners use the same lookup even when a topology
            // edit moves the first occurrence of a shared UV.
            let key = |p: DVec2| {
                p.to_array()
                    .map(crate::unwrapping::topology::canonical_f64_bits)
            };
            let mut exact = std::collections::HashMap::new();
            if shift == DVec2::ZERO {
                exact.extend(a.iter().zip(b).map(|(&p, &q)| (key(p), q)));
            }
            let points = c
                .points
                .iter()
                .map(|&p| {
                    exact
                        .get(&key(p))
                        .copied()
                        .unwrap_or_else(|| rounded(fit.transform_point(p + shift, a[0])))
                })
                .collect();
            seed.push(UvChart { points, weight: 1. });
        }
    }
    let verify = |stored: &[UvChart]| -> LayoutResult<Option<f64>> {
        let mut tris = Vec::new();
        for (i, c) in stored.iter().enumerate() {
            let negative = |p: &[DVec2]| (p[1] - p[0]).perp_dot(p[2] - p[0]).is_sign_negative();
            if source[i]
                .points
                .chunks_exact(3)
                .zip(c.points.chunks_exact(3))
                .any(|(a, b)| negative(a) != negative(b))
            {
                return Ok(None);
            }
            tris.extend(c.points.chunks_exact(3).map(|t| UvTriangle {
                points: [t[0], t[1], t[2]],
                chart_id: i as i32,
            }));
        }
        let audit = validate_with_border(
            &tris,
            &ValidationOptions {
                width: size.x,
                height: size.y,
                padding: options.padding as f64,
                budget: 90_000_000,
                ..Default::default()
            },
            border_px as f64,
            None,
            token,
        )?;
        if !audit.is_valid() {
            return Ok(None);
        }
        let rules = inspect_layout(source, stored, options, border_px, groups, token)?;
        Ok(rules
            .charts
            .iter()
            .all(|c| c.passed())
            .then_some(100. * audit.total_area / size.element_product()))
    };
    if complete && let Some(fill_percent) = verify(&seed)? {
        return Ok(StableLayout {
            stored: seed,
            fill_percent,
            attempts: 0,
        });
    }
    if locked.len() == source.len() || scales.is_empty() {
        return Err(needs_full(
            "Existing placements violate margins or group rules, or no shared density remains",
        ));
    }
    let mut mixed = source.to_vec();
    let mut frozen = vec![false; source.len()];
    for &i in &locked {
        frozen[i] = true;
        mixed[i] = seed[i].clone()
    }
    let mut rules = Vec::new();
    if !locked.is_empty() {
        rules.push(PackGroup {
            charts: locked,
            layout: GroupLayout::Pinned,
            ..Default::default()
        })
    }
    for g in groups {
        let mut mobile = g.clone();
        mobile.charts.retain(|&i| !frozen[i]);
        if mobile.charts.is_empty() {
            continue;
        }
        if g.layout != GroupLayout::Free && mobile.charts.len() != g.charts.len() {
            return Err(needs_full(
                "A rigid group cannot move without moving an unchanged member",
            ));
        }
        rules.push(mobile)
    }
    scales.sort_unstable_by(f64::total_cmp);
    let scale = scales[scales.len() / 2];
    let plan = Plan::new(&mixed, &rules, options, border_px as f64, token).map_err(|e| {
        if e.cause == UvError::InvalidInput {
            needs_full("Frozen charts conflict with the requested border or padding")
        } else {
            e
        }
    })?;
    // Use old matched corners as targets for the first contour searches.
    // A resized mesh keeps the fitted outline as its approximate target.
    let targets: Vec<Vec<DVec2>> = plan
        .units
        .iter()
        .map(|unit| {
            let mut points = Vec::new();
            for m in &unit.members {
                let Some(prior) = previous[m.id] else {
                    return Vec::new();
                };
                let old = &prior.stored.points;
                points.extend_from_slice(if old.len() == source[m.id].points.len() {
                    old
                } else {
                    &seed[m.id].points
                });
            }
            points
        })
        .collect();
    let has_targets = targets.iter().any(|t| !t.is_empty());
    let shapes = plan.prepare(&mixed, token)?;
    let refs = shapes.iter().collect::<Vec<_>>();
    let border = border_px as f64 + 0.004;
    let gap = options.padding as f64 + 0.008;
    let search = Search {
        shapes: &refs,
        obstacles: &plan.obstacles,
        options,
        dimensions: size - DVec2::splat(2. * border - gap),
        gap,
        border,
        start,
        cancel: token,
        irregular: true,
    };
    let attempts = if options.max_attempts == 0 {
        64
    } else {
        options.max_attempts
    };
    for seq in 0..attempts {
        check_cancel(token)?;
        if search.stopped() {
            break;
        }
        let Some((placements, _, _)) = plan.propose(&search, &mixed, scale, |job| {
            if has_targets && seq < 2 {
                job.attempt_near(scale, seq, &targets)
            } else {
                job.attempt(seq, scale, None)
            }
        }) else {
            continue;
        };
        for (i, c) in source.iter().enumerate() {
            if !frozen[i] {
                seed[i].points = c
                    .points
                    .iter()
                    .map(|&p| rounded(placements[i].transform_point(p, c.points[0])))
                    .collect();
            }
        }
        if let Some(fill_percent) = verify(&seed)? {
            return Ok(StableLayout {
                stored: seed,
                fill_percent,
                attempts: seq + 1,
            });
        }
    }
    Err(needs_full(
        "No verified gap at the previous density within this search budget",
    ))
}
