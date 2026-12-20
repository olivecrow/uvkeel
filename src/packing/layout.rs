//! Compile ordered groups to packing units. Members keep their original IDs
//! through verification. Absolute pins are rasterized in destination pixels.
mod audit;
mod reuse;
use super::{
    PackOptions, PackResult, PreparedChart, Search, check_options, solve,
    strategies::{Candidate, Obstacle},
};
use crate::{
    check_cancel,
    error::{Result, UvError},
    types::{Placement, RotationMode, UvChart},
    validation::{UvTriangle, ValidationOptions, validate_with_border},
};
pub use audit::{ChartAudit, LayoutAudit, inspect_layout};
use glam::DVec2;
pub use reuse::{Previous, StableLayout, fit_similarity, reuse_layout};
use std::{sync::atomic::AtomicBool, time::Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GroupLayout {
    #[default]
    Free,
    Preserve,
    Pinned,
    Row,
    Column,
    /// Row-major from the bottom left. The last row may be incomplete.
    Grid(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Distribution {
    /// Constant pixel gutters between successive rows and columns.
    #[default]
    Gaps,
    /// Equidistant centers with at least the requested pixel gutter.
    Centers,
}

#[derive(Clone, Debug)]
pub struct PackGroup {
    /// Zero-based input indices in layout order. Each chart may occur once.
    pub charts: Vec<usize>,
    pub layout: GroupLayout,
    /// Applied to the whole unit for rigid groups, individually for Free.
    pub rotation: RotationMode,
    pub density_scale: f64,
    /// Position inside the cell, from (0,0) bottom left to (1,1) top right.
    pub align: DVec2,
    pub distribute: Distribution,
    /// None inherits padding. A small additional guard protects Float32 output.
    pub gap_px: Option<f64>,
    /// Upper bound on destination pixels per source unit for this group.
    pub max_scale: Option<f64>,
}
impl Default for PackGroup {
    fn default() -> Self {
        Self {
            charts: vec![],
            layout: GroupLayout::Free,
            rotation: RotationMode::Fixed,
            density_scale: 1.,
            align: DVec2::ZERO,
            distribute: Distribution::Gaps,
            gap_px: None,
            max_scale: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LayoutError {
    pub cause: UvError,
    /// Zero-based group or chart indices when a specific conflict was identified.
    pub group: Option<usize>,
    pub chart: Option<usize>,
    pub other_chart: Option<usize>,
    pub detail: &'static str,
}
impl From<UvError> for LayoutError {
    fn from(cause: UvError) -> Self {
        Self {
            cause,
            group: None,
            chart: None,
            other_chart: None,
            detail: "",
        }
    }
}
impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.cause)?;
        if !self.detail.is_empty() {
            write!(f, " ({})", self.detail)?;
        }
        Ok(())
    }
}
impl std::error::Error for LayoutError {}
type LayoutResult<T> = std::result::Result<T, LayoutError>;

#[derive(Clone, Copy)]
struct Member {
    id: usize,
    weight: f64,
    first: DVec2,
    size: DVec2,
}

pub(super) struct Unit {
    members: Vec<Member>,
    pub group: Option<usize>,
    rotation: RotationMode,
    columns: usize,
    align: DVec2,
    distribution: Distribution,
    gap: f64,
}

fn bounds(points: &[DVec2]) -> (DVec2, DVec2) {
    points
        .iter()
        .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(lo, hi), &p| {
            (lo.min(p), hi.max(p))
        })
}

// Track origins for variable-size cells. For centers, the widest adjacent
// pair sets the pitch. Accumulated pixel gaps never scale with the artwork.
fn tracks(widths: &[f64], gap: f64, centers: bool) -> Vec<f64> {
    let mut pos = vec![0.; widths.len()];
    let step = if centers {
        widths
            .windows(2)
            .map(|w| (w[0] + w[1]) * 0.5)
            .fold(0., f64::max)
            + gap
    } else {
        0.
    };
    for i in 1..widths.len() {
        pos[i] = if centers {
            step * i as f64 + (widths[0] - widths[i]) * 0.5
        } else {
            pos[i - 1] + widths[i - 1] + gap
        };
    }
    pos
}

impl Unit {
    fn new(
        group: Option<usize>,
        rule: &PackGroup,
        charts: &[UvChart],
        ids: &[usize],
        padding: f64,
    ) -> LayoutResult<Self> {
        let columns = match rule.layout {
            GroupLayout::Row => ids.len(),
            GroupLayout::Column => 1,
            GroupLayout::Grid(n) => n,
            _ => 0,
        };
        let mut members = Vec::with_capacity(ids.len());
        for &id in ids {
            let source = &charts[id];
            let weight = source.weight * rule.density_scale;
            if !weight.is_finite()
                || weight <= 0.
                || (rule.layout == GroupLayout::Preserve && source.weight != charts[ids[0]].weight)
            {
                return Err(LayoutError {
                    group,
                    chart: Some(id),
                    detail: "Invalid density or unequal weights in preserve",
                    ..UvError::InvalidInput.into()
                });
            }
            let (lo, hi) = bounds(&source.points);
            members.push(Member {
                id,
                weight,
                first: (source.points[0] - lo) * weight,
                size: (hi - lo) * weight,
            });
        }
        Ok(Self {
            members,
            group,
            rotation: rule.rotation,
            columns,
            align: rule.align,
            distribution: rule.distribute,
            gap: rule.gap_px.unwrap_or(padding) + 0.008,
        })
    }

    fn offsets(&self, charts: &[UvChart], gap: f64) -> Vec<DVec2> {
        if self.columns == 0 {
            let anchor = charts[self.members[0].id].points[0];
            return self
                .members
                .iter()
                .map(|m| (charts[m.id].points[0] - anchor) * m.weight)
                .collect();
        }
        let cols = self.columns;
        let rows = self.members.len().div_ceil(cols);
        let mut widths = vec![0f64; cols];
        let mut heights = vec![0f64; rows];
        for (i, m) in self.members.iter().enumerate() {
            widths[i % cols] = widths[i % cols].max(m.size.x);
            heights[i / cols] = heights[i / cols].max(m.size.y);
        }
        let centers = self.distribution == Distribution::Centers;
        let x = tracks(&widths, gap, centers);
        let y = tracks(&heights, gap, centers);
        let mut align = self.align;
        if centers && cols > 1 {
            align.x = 0.5;
        }
        if centers && rows > 1 {
            align.y = 0.5;
        }
        let mut positions: Vec<_> = self
            .members
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let (c, r) = (i % cols, i / cols);
                DVec2::new(x[c], y[r])
                    + (DVec2::new(widths[c], heights[r]) - m.size) * align
                    + m.first
            })
            .collect();
        let anchor = positions[0];
        for p in &mut positions {
            *p -= anchor;
        }
        positions
    }

    fn prepare(&self, charts: &[UvChart], gap: f64) -> Result<PreparedChart> {
        let offsets = self.offsets(charts, gap);
        let mut points =
            Vec::with_capacity(self.members.iter().map(|m| charts[m.id].points.len()).sum());
        for (m, origin) in self.members.iter().zip(offsets) {
            let src = &charts[m.id].points;
            points.extend(src.iter().map(|p| (*p - src[0]) * m.weight + origin));
        }
        PreparedChart::new(&UvChart { points, weight: 1. }, self.rotation)
    }
}

pub(super) struct Plan {
    pub units: Vec<Unit>,
    pub obstacles: Vec<Obstacle>,
    pub pinned_area: f64,
    pins: Vec<usize>,
    dynamic: Vec<usize>,
    pub cap: f64,
    pub cap_chart: Option<usize>,
    owners: Vec<Option<usize>>,
}

impl Plan {
    pub fn arranged(&self) -> bool {
        !self.dynamic.is_empty()
    }
    fn new(
        charts: &[UvChart],
        rules: &[PackGroup],
        options: &PackOptions,
        border: f64,
        token: &AtomicBool,
    ) -> LayoutResult<Self> {
        let mut plan = Self {
            units: vec![],
            obstacles: vec![],
            pinned_area: 0.,
            pins: vec![],
            dynamic: vec![],
            cap: f64::INFINITY,
            cap_chart: None,
            owners: vec![None; charts.len()],
        };
        let padding = options.padding as f64;
        let image = DVec2::new(options.width as f64, options.height as f64);
        let mut pinned = Vec::new();
        for (index, g) in rules.iter().enumerate() {
            check_cancel(token)?;
            let group = Some(index);
            let arranged = matches!(
                g.layout,
                GroupLayout::Row | GroupLayout::Column | GroupLayout::Grid(_)
            );
            let absolute = g.layout == GroupLayout::Pinned;
            if g.charts.is_empty()
                || g.charts.len() > charts.len()
                || !g.density_scale.is_finite()
                || g.density_scale <= 0.
                || g.max_scale.is_some_and(|s| !s.is_finite() || s <= 0.)
                || matches!(g.layout, GroupLayout::Grid(n) if n == 0 || n>g.charts.len())
                || g.gap_px
                    .is_some_and(|s| !s.is_finite() || s < padding || s > 32768.)
                || !g.align.is_finite()
                || g.align.min_element() < 0.
                || g.align.max_element() > 1.
                || (!arranged
                    && (g.gap_px.is_some()
                        || g.distribute != Distribution::Gaps
                        || g.align != DVec2::ZERO))
                || (absolute
                    && (g.density_scale != 1.
                        || g.max_scale.is_some()
                        || g.rotation != RotationMode::Fixed))
            {
                return Err(LayoutError {
                    group,
                    detail: "Incompatible layout, spacing, rotation or density settings",
                    ..UvError::InvalidInput.into()
                });
            }
            for &id in &g.charts {
                if id >= charts.len() || plan.owners[id].replace(index).is_some() {
                    return Err(LayoutError {
                        group,
                        chart: Some(id),
                        detail: "Unknown or repeated chart",
                        ..UvError::InvalidInput.into()
                    });
                }
                let chart = &charts[id];
                if let Some(max) = g.max_scale {
                    let limit = max / (g.density_scale * chart.weight);
                    if limit < plan.cap {
                        plan.cap = limit;
                        plan.cap_chart = Some(id);
                    }
                }
                if absolute {
                    if chart.weight != 1. {
                        return Err(LayoutError {
                            group,
                            chart: Some(id),
                            detail: "Pinned charts require weight one",
                            ..UvError::InvalidInput.into()
                        });
                    }
                    let stored = UvChart {
                        weight: 1.,
                        points: chart
                            .points
                            .iter()
                            .map(|p| (*p / image).as_vec2().as_dvec2() * image)
                            .collect(),
                    };
                    let shape =
                        PreparedChart::new(&stored, RotationMode::Fixed).map_err(|cause| {
                            LayoutError {
                                group,
                                chart: Some(id),
                                ..cause.into()
                            }
                        })?;
                    let min = bounds(&stored.points).0;
                    pinned.extend(stored.points.chunks_exact(3).map(|t| UvTriangle {
                        chart_id: id as i32,
                        points: [t[0], t[1], t[2]],
                    }));
                    plan.pins.push(id);
                    plan.obstacles.push(Obstacle { shape, min });
                } else if g.layout == GroupLayout::Free {
                    plan.units
                        .push(Unit::new(group, g, charts, &[id], padding)?)
                }
            }
            if !absolute && g.layout != GroupLayout::Free {
                if arranged && g.charts.len() > 1 {
                    // No positive scale can rescue a layout whose gaps alone
                    // exceed the entire atlas. Identify it before starting a search.
                    let cols = match g.layout {
                        GroupLayout::Grid(c) => c,
                        GroupLayout::Row => g.charts.len(),
                        _ => 1,
                    };
                    let rows = g.charts.len().div_ceil(cols);
                    let gutters = DVec2::new((cols - 1) as f64, (rows - 1) as f64)
                        * (g.gap_px.unwrap_or(padding) + 0.008);
                    let space = image - DVec2::splat(2. * border + 0.008);
                    let fits = match g.rotation {
                        RotationMode::Fixed => gutters.cmplt(space).all(),
                        RotationMode::Quarter => {
                            gutters.cmplt(space).all()
                                || DVec2::new(gutters.y, gutters.x).cmplt(space).all()
                        }
                        RotationMode::Auto => gutters.length() < space.length(),
                    };
                    if !fits {
                        return Err(LayoutError {
                            group,
                            detail: "The ordered gaps alone exceed the atlas",
                            ..UvError::NoValidLayout.into()
                        });
                    }
                    plan.dynamic.push(plan.units.len());
                }
                plan.units
                    .push(Unit::new(group, g, charts, &g.charts, padding)?)
            }
        }
        let fallback = PackGroup {
            rotation: options.rotation,
            ..Default::default()
        };
        for (id, owner) in plan.owners.iter().enumerate() {
            if owner.is_none() {
                plan.units
                    .push(Unit::new(None, &fallback, charts, &[id], padding)?);
            }
        }
        if !pinned.is_empty() {
            let mut flags = vec![0; pinned.len()];
            let summary = validate_with_border(
                &pinned,
                &ValidationOptions {
                    width: image.x,
                    height: image.y,
                    padding,
                    ..Default::default()
                },
                border,
                Some(&mut flags),
                token,
            )?;
            if !summary.is_valid() {
                let pair = summary.examples.first();
                let id = pair
                    .map(|p| p.triangle_a)
                    .or_else(|| flags.iter().position(|&f| f != 0))
                    .map(|i| pinned[i].chart_id as usize);
                return Err(LayoutError {
                    cause: if summary.incomplete {
                        UvError::NoValidLayout
                    } else {
                        UvError::InvalidInput
                    },
                    group: id.and_then(|i| plan.owners[i]),
                    chart: id,
                    other_chart: pair.map(|p| pinned[p.triangle_b].chart_id as usize),
                    detail: if summary.incomplete {
                        "Pin validation incomplete"
                    } else {
                        "Pinned UVs violate bounds, padding or geometry"
                    },
                });
            }
            plan.pinned_area = summary.total_area;
        }
        Ok(plan)
    }

    pub fn prepare(
        &self,
        charts: &[UvChart],
        token: &AtomicBool,
    ) -> LayoutResult<Vec<PreparedChart>> {
        self.units
            .iter()
            .map(|u| {
                check_cancel(token)?;
                u.prepare(charts, 0.).map_err(|cause| LayoutError {
                    group: u.group,
                    chart: Some(u.members[0].id),
                    ..cause.into()
                })
            })
            .collect()
    }

    pub fn first_chart(&self, unit: usize) -> usize {
        self.units[unit].members[0].id
    }

    pub fn pinned_placements(&self, charts: &[UvChart]) -> Vec<Placement> {
        let mut output = vec![Placement::default(); charts.len()];
        for &id in &self.pins {
            output[id] = Placement {
                scaled_rot: DVec2::X,
                offset: charts[id].points[0],
            };
        }
        output
    }

    // Rigid charts already have internal gutters. Search only scales at
    // which they survive, otherwise a failed small warm start shrinks forever.
    pub fn lower_bound(
        &self,
        charts: &[UvChart],
        upper: f64,
        padding: f64,
        token: &AtomicBool,
    ) -> LayoutResult<f64> {
        let mut lower = 0.;
        for unit in self
            .units
            .iter()
            .filter(|u| u.columns == 0 && u.members.len() > 1)
        {
            let mut triangles = Vec::new();
            let anchor = charts[unit.members[0].id].points[0];
            for m in &unit.members {
                triangles.extend(charts[m.id].points.chunks_exact(3).map(|t| UvTriangle {
                    chart_id: m.id as i32,
                    points: std::array::from_fn(|i| (t[i] - anchor) * m.weight),
                }));
            }
            let check = |s: f64| {
                validate_with_border(
                    &triangles,
                    &ValidationOptions {
                        padding: padding / s,
                        check_bounds: false,
                        ..Default::default()
                    },
                    0.,
                    None,
                    token,
                )
            };
            let audit = check(upper)?;
            if !audit.is_valid() {
                let pair = audit.examples.first();
                return Err(LayoutError {
                    cause: UvError::NoValidLayout,
                    group: unit.group,
                    chart: pair.map(|p| triangles[p.triangle_a].chart_id as usize),
                    other_chart: pair.map(|p| triangles[p.triangle_b].chart_id as usize),
                    detail: if audit.incomplete {
                        "Preserved layout validation incomplete"
                    } else {
                        "Preserved layout cannot meet padding at maximum scale"
                    },
                });
            }
            if padding > 0. {
                let (mut lo, mut hi) = (0., upper);
                for _ in 0..14 {
                    let mid = (lo + hi) * 0.5;
                    if check(mid)?.is_valid() {
                        hi = mid
                    } else {
                        lo = mid
                    }
                }
                lower = f64::max(lower, hi);
            }
        }
        Ok(lower)
    }

    pub fn propose(
        &self,
        search: &Search,
        charts: &[UvChart],
        scale: f64,
        run: impl FnOnce(&Search) -> Option<Candidate>,
    ) -> Option<Candidate> {
        // Only arranged groups depend on the trial scale. Reference other
        // shapes directly so a large atlas is never copied for each lane.
        let mut rebuilt = Vec::with_capacity(self.dynamic.len());
        for &i in &self.dynamic {
            let u = &self.units[i];
            if search.stopped() {
                return None;
            }
            rebuilt.push((i, u.prepare(charts, u.gap / scale).ok()?));
        }
        let mut refs = search.shapes.to_vec();
        for (i, shape) in &rebuilt {
            refs[*i] = shape;
        }
        let (packed, order, method) = run(&Search {
            shapes: &refs,
            ..*search
        })?;
        let mut output = self.pinned_placements(charts);
        for (unit, placement) in self.units.iter().zip(packed) {
            let mut add = |m: &Member, origin: DVec2| {
                output[m.id] = Placement {
                    scaled_rot: placement.scaled_rot * m.weight,
                    offset: placement.scaled_rot.rotate(origin) + placement.offset,
                };
            };
            if unit.members.len() == 1 {
                add(&unit.members[0], DVec2::ZERO);
            } else {
                for (m, origin) in unit
                    .members
                    .iter()
                    .zip(unit.offsets(charts, unit.gap / scale))
                {
                    add(m, origin);
                }
            }
        }
        Some((output, order, method))
    }
}

/// Pack groups with an independent atlas margin. Pins use absolute destination
/// pixel coordinates. Unlisted charts inherit the global rotation policy.
/// Placements always follow the original chart order.
pub fn pack_constrained(
    charts: &[UvChart],
    options: &PackOptions,
    border_px: i32,
    groups: &[PackGroup],
    token: &AtomicBool,
) -> LayoutResult<PackResult> {
    let start = Instant::now();
    check_options(charts, options, border_px, token)?;
    if groups.is_empty() {
        return solve(charts, options, border_px, None, token, start);
    }
    let plan = Plan::new(charts, groups, options, border_px as f64, token)?;
    solve(charts, options, border_px, Some(&plan), token, start)
}
