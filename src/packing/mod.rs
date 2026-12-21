//! Similarity-only packing. Search in pixels, verify after normalized Float32 rounding.
mod layout;
mod profile;
mod shape;
mod strategies;
mod verify;

use crate::{
    MAX_CHARTS, MAX_TRIANGLES, check_cancel,
    error::{Result, UvError},
    types::{PackMethod, Placement, RotationMode, StopReason, UpperBoundReason, UvChart},
    worker_pool,
};
use glam::DVec2;
use layout::Plan;
pub use layout::{
    ChartAudit, Distribution, GroupLayout, LayoutAudit, LayoutError, PackGroup, Previous,
    StableLayout, fit_similarity, inspect_layout, pack_constrained, reuse_layout,
};
use rayon::prelude::*;
use shape::PreparedChart;
use std::{sync::atomic::AtomicBool, time::Instant};
use strategies::{Candidate, MAX_RECTS_LIMIT, Search};
use verify::verify_float32_layout;

/// Padding applies both between charts and around the atlas border.
#[derive(Clone, Copy, Debug)]
pub struct PackOptions {
    pub width: i32,
    pub height: i32,
    pub padding: i32,
    pub workers: usize,
    pub seed: i32,
    /// Zero uses the time budget alone.
    pub max_attempts: usize,
    pub rotation: RotationMode,
    pub boxes_only: bool,
    pub max_seconds: f64,
    pub target_percent: f64,
}
impl Default for PackOptions {
    fn default() -> Self {
        Self {
            width: 2048,
            height: 2048,
            padding: 4,
            workers: 4,
            seed: 37,
            max_attempts: 0,
            rotation: RotationMode::Auto,
            boxes_only: false,
            max_seconds: 5.,
            target_percent: 75.,
        }
    }
}

/// Placements follow input order. The scale excludes per-chart weights.
#[derive(Debug, Default)]
pub struct PackResult {
    pub placements: Vec<Placement>,
    pub scale_px_per_unit: f64,
    pub fill_percent: f64,
    pub upper_bound_percent: f64,
    pub upper_bound_reason: UpperBoundReason,
    pub limiting_chart: Option<usize>,
    pub method: PackMethod,
    pub stop_reason: StopReason,
    pub attempts: usize,
    /// Geometrically complete proposals, including lower-scoring candidates.
    pub completed: usize,
    pub workers_used: usize,
    pub elapsed_ms: f64,
    pub first_solution_ms: f64,
    pub best_solution_ms: f64,
    pub history_by_second: Vec<f64>,
}
impl PackResult {
    fn record_time(&mut self, job: &Search) {
        let elapsed = job.start.elapsed().as_secs_f64();
        self.elapsed_ms = elapsed * 1000.;
        self.history_by_second.resize(
            elapsed.min(job.options.max_seconds) as usize,
            self.fill_percent,
        );
    }
    fn accept(
        &mut self,
        job: &Search,
        scale: f64,
        fill: f64,
        placements: Vec<Placement>,
        method: PackMethod,
    ) {
        self.record_time(job);
        if self.placements.is_empty() {
            self.first_solution_ms = self.elapsed_ms
        }
        self.best_solution_ms = self.elapsed_ms;
        self.method = method;
        self.scale_px_per_unit = scale;
        self.fill_percent = fill;
        self.placements = placements;
    }
}

// Solve sum((scale*w + gap)*(scale*h + gap)) <= available area.
// Only valid when every shape reserves its entire aligned bounding box.
fn rectangle_area_bound(shapes: &[PreparedChart], dimensions: DVec2, gap: f64) -> f64 {
    let remaining = dimensions.x * dimensions.y - shapes.len() as f64 * gap * gap;
    if remaining <= 0. {
        return 0.;
    }
    let mut area = 0.;
    let mut linear = 0.;
    for shape in shapes {
        area += shape.size.x * shape.size.y;
        linear += shape.size.x + shape.size.y;
    }
    linear *= gap;
    2. * remaining / (linear + (linear * linear + 4. * area * remaining).sqrt())
}

impl Search<'_> {
    fn single_chart(&self, scale: f64) -> Vec<Placement> {
        let shape = &self.shapes[0];
        let available = self.dimensions - DVec2::splat(self.gap);
        let turn = usize::from(
            shape.rotation != RotationMode::Fixed
                && (shape.size * scale)
                    .cmpgt(available + DVec2::splat(1e-8))
                    .any(),
        );
        vec![shape.place(turn, scale, DVec2::splat(self.border))]
    }

    fn square_grid(&self, side: f64) -> Result<(f64, Vec<Placement>)> {
        let count = self.shapes.len();
        let mut columns = 1;
        let mut scale = 0.;
        for cols in 1..=count {
            let cell = (self.dimensions.x / cols as f64)
                .min(self.dimensions.y / count.div_ceil(cols) as f64);
            if cell > self.gap + side * scale {
                columns = cols;
                scale = (cell - self.gap) / side;
            }
        }
        if scale <= 0. {
            return Err(UvError::NoValidLayout);
        }
        let placements = self
            .shapes
            .iter()
            .enumerate()
            .map(|(i, shape)| {
                let cell = DVec2::new((i % columns) as f64, (i / columns) as f64);
                shape.place(
                    0,
                    scale,
                    cell * (side * scale + self.gap) + DVec2::splat(self.border),
                )
            })
            .collect();
        Ok((scale, placements))
    }

    fn search(
        &self,
        charts: &[UvChart],
        plan: Option<&Plan>,
        lower: f64,
        upper: f64,
        result: &mut PackResult,
    ) -> Result<()> {
        let options = self.options;
        let count = self.shapes.len();
        let border = self.border.floor();
        let propose = |scale: f64, sequence: Option<usize>, previous: Option<&[usize]>| {
            let run = |job: &Search| -> Option<Candidate> {
                if let Some(seq) = sequence {
                    job.attempt(seq, scale, previous)
                } else {
                    job.pack_shelf(scale)
                        .map(|(p, o)| (p, o, PackMethod::Shelf))
                }
            };
            if let Some(plan) = plan {
                plan.propose(self, charts, scale, run)
            } else {
                run(self)
            }
        };
        let limit = if options.max_attempts == 0 {
            i32::MAX as usize
        } else {
            options.max_attempts
        };
        // Establish a cheap fallback before the first parallel batch.
        if limit > 1 && self.obstacles.is_empty() {
            let mut scale = lower + (upper - lower) * if count <= 64 { 0.85 } else { 0.54 };
            for _ in 0..4 {
                if self.stopped() || result.attempts >= limit {
                    break;
                }
                result.attempts += 1;
                if let Some((placements, _, _)) = propose(scale, None, None)
                    && let Some(fill) =
                        verify_float32_layout(charts, &placements, options, border, self.cancel)?
                {
                    result.completed += 1;
                    result.accept(self, scale, fill, placements, PackMethod::Shelf);
                    break;
                }
                scale = lower + (scale - lower) * 0.65;
            }
        }
        let mut order: Option<Vec<usize>> = None;
        let mut high = upper;
        let mut stale = 0;
        let mut pool = None;
        while !self.stopped()
            && result.attempts < limit
            && result.fill_percent < options.target_percent
        {
            let batch = options.workers.min(limit - result.attempts);
            let low = result.scale_px_per_unit;
            let previous = order.as_deref();
            let trial = |lane: usize| {
                let sequence = result.attempts + lane;
                let fraction = (lane as f64 + 0.5) / batch as f64;
                // Cover the full interval initially, then favor small gains.
                let fraction = if previous.is_some() && batch >= 4 {
                    fraction * fraction
                } else {
                    fraction
                };
                let scale = if count == 1 {
                    // With just one free unit there is no order to mutate.
                    // Bisect the remaining interval, including pinned cavities.
                    let from = low.max(lower);
                    from + (high - from) * (lane + 1) as f64 / (batch + 1) as f64
                } else if limit == 1 {
                    lower + (upper - lower) * 0.45
                } else if previous.is_none()
                    && let Some(seed) = self.initial_scale_fraction(sequence, batch)
                {
                    lower + (upper - lower) * seed
                } else if count <= MAX_RECTS_LIMIT
                    && (self.obstacles.is_empty() || low > 0.)
                    && (sequence == 1 || sequence.is_multiple_of(8) || sequence % 8 == 2)
                {
                    // Nesting is not monotone: at low scales a fixed gutter
                    // can be larger than the cavity it must pass through.
                    upper * (1. - 1e-7)
                } else if low == 0. {
                    lower
                        + (high - lower)
                            * if batch == 1 {
                                0.68
                            } else if lane == 0 {
                                0.45
                            } else {
                                0.60 + 0.39 * fraction
                            }
                } else {
                    low + (high - low) * fraction
                };
                let scale = scale.max(lower);
                (scale, propose(scale, Some(sequence), previous))
            };
            let mut trials: Vec<_> = if batch == 1 {
                vec![trial(0)]
            } else {
                if pool.is_none() {
                    pool = worker_pool(batch)?
                }
                pool.as_ref()
                    .unwrap()
                    .install(|| (0..batch).into_par_iter().map(trial).collect())
            };
            result.workers_used = result.workers_used.max(batch);
            check_cancel(self.cancel)?;
            result.attempts += batch;
            result.completed += trials
                .iter()
                .filter(|(_, candidate)| candidate.is_some())
                .count();
            trials.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut failed = upper;
            for (scale, candidate) in trials {
                if let Some((placements, ids, method)) = candidate
                    && scale > low
                    && let Some(fill) =
                        verify_float32_layout(charts, &placements, options, border, self.cancel)?
                    && fill > result.fill_percent
                {
                    result.accept(self, scale, fill, placements, method);
                    order = Some(ids);
                    break;
                }
                failed = scale;
            }
            let best = result.scale_px_per_unit;
            stale = if best > low { 0 } else { stale + 1 };
            // Retain headroom after failures because changing order and
            // orientation can fit a larger scale on the next pass.
            high = if count == 1 {
                high.min(failed)
            } else if best == 0. {
                failed.min(lower + (high - lower) * 0.85).max(lower)
            } else if order.is_none() {
                failed.max(low * 1.001).min(upper)
            } else {
                let headroom = if stale == 0 && batch >= 4 && count > MAX_RECTS_LIMIT {
                    0.053
                } else if stale < 4 {
                    0.013
                } else {
                    0.004
                };
                upper.min(failed.clamp(best * (1. + headroom), best * 1.08))
            };
            if best >= upper * 0.99999 {
                result.stop_reason = StopReason::Bound;
                break;
            }
            if (count == 1 && high - best <= upper * 1e-7)
                || (!self.irregular && stale >= 12)
                || (best == 0. && stale >= 20)
            {
                result.stop_reason = StopReason::Stalled;
                break;
            }
        }
        if result.fill_percent >= options.target_percent {
            result.stop_reason = StopReason::Target
        } else if self.stopped() {
            result.stop_reason = StopReason::TimeLimit
        }
        Ok(())
    }
}

/// Pack ordered charts. A set cancellation token always discards the partial result.
pub fn pack(charts: &[UvChart], options: &PackOptions, token: &AtomicBool) -> Result<PackResult> {
    let start = Instant::now();
    check_options(charts, options, options.padding, token)?;
    solve(charts, options, options.padding, None, token, start).map_err(|e| e.cause)
}

fn check_options(
    charts: &[UvChart],
    options: &PackOptions,
    border_px: i32,
    token: &AtomicBool,
) -> Result<()> {
    check_cancel(token)?;
    if charts.is_empty()
        || charts.len() > MAX_CHARTS
        || charts.iter().map(|c| c.points.len()).sum::<usize>() > MAX_TRIANGLES * 3
        || charts
            .iter()
            .any(|c| c.points.is_empty() || !c.points.len().is_multiple_of(3))
        || !(32..=32768).contains(&options.width)
        || !(32..=32768).contains(&options.height)
        || options.padding < 0
        || border_px < 0
        || i64::from(border_px) * 2 >= i64::from(options.width.min(options.height))
        || i64::from(options.padding) * 2 >= i64::from(options.width.min(options.height))
        || !(1..=16).contains(&options.workers)
        || options.max_attempts > i32::MAX as usize
        || !(options.max_seconds > 0. && options.max_seconds <= 120.)
        || !(options.target_percent > 0. && options.target_percent <= 100.)
    {
        return Err(UvError::InvalidInput);
    }
    Ok(())
}

fn solve(
    charts: &[UvChart],
    options: &PackOptions,
    border_px: i32,
    plan: Option<&Plan>,
    token: &AtomicBool,
    start: Instant,
) -> std::result::Result<PackResult, LayoutError> {
    // A small guard absorbs Float32 rounding at up to 32768 pixels.
    let border = border_px as f64 + 0.004;
    let gap = options.padding as f64 + 0.008;
    let image = DVec2::new(options.width as f64, options.height as f64);
    let dimensions = image - DVec2::splat(2. * border - gap);
    let available = dimensions - DVec2::splat(gap);
    let check = || {
        check_cancel(token)?;
        if start.elapsed().as_secs_f64() >= options.max_seconds {
            Err(UvError::NoValidLayout)
        } else {
            Ok(())
        }
    };
    let mut shapes = if let Some(plan) = plan {
        plan.prepare(charts, token)?
    } else {
        charts
            .iter()
            .map(|c| {
                check()?;
                PreparedChart::new(c, options.rotation)
            })
            .collect::<Result<Vec<_>>>()?
    };
    let pinned = plan.map_or(0., |p| p.pinned_area);
    if shapes.is_empty() {
        let placements = plan.unwrap().pinned_placements(charts);
        let fill = verify_float32_layout(charts, &placements, options, border_px as f64, token)?
            .ok_or(UvError::NoValidLayout)?;
        return Ok(PackResult {
            placements,
            scale_px_per_unit: 1.,
            fill_percent: fill,
            upper_bound_percent: fill,
            stop_reason: StopReason::Bound,
            workers_used: 1,
            elapsed_ms: start.elapsed().as_secs_f64() * 1000.,
            ..Default::default()
        });
    }
    let area = shapes.iter().map(|s| s.area).sum::<f64>();
    let percent = 100. * area / (image.x * image.y);
    let fit = |size: DVec2, rotation| {
        let scale = (available / size).min_element();
        if rotation == RotationMode::Fixed {
            scale
        } else {
            scale.max((available / DVec2::new(size.y, size.x)).min_element())
        }
    };
    let mut upper = ((available.x * available.y - pinned).max(0.) / area).sqrt();
    let mut result = PackResult {
        workers_used: 1,
        ..Default::default()
    };
    for (index, shape) in shapes.iter_mut().enumerate() {
        let rotation = shape.rotation;
        let fit = |size| fit(size, rotation);
        if !options.boxes_only && rotation == RotationMode::Auto && fit(shape.size) < upper {
            shape.align_diagonal(fit, check)?;
        }
        if fit(shape.size) < upper {
            upper = fit(shape.size);
            result.limiting_chart = Some(plan.map_or(index, |p| p.first_chart(index)));
            result.upper_bound_reason = UpperBoundReason::ChartExtent;
        }
    }
    let obstacles = plan.map_or(&[][..], |p| p.obstacles.as_slice());
    let irregular = !obstacles.is_empty()
        || (!options.boxes_only
            && (shapes.iter().any(|s| !s.solid()) || plan.is_some_and(|p| p.arranged())));
    if !irregular {
        let bound = rectangle_area_bound(&shapes, dimensions, gap);
        if bound < upper {
            upper = bound;
            result.upper_bound_reason = UpperBoundReason::RectangleArea;
            result.limiting_chart = None;
        }
    }
    if let Some(plan) = plan
        && plan.cap < upper
    {
        upper = plan.cap;
        result.limiting_chart = plan.cap_chart;
        result.upper_bound_reason = UpperBoundReason::DensityLimit;
    }
    if upper <= 0. || !upper.is_finite() {
        return Err(UvError::NoValidLayout.into());
    }
    let lower = match plan {
        Some(p) => p.lower_bound(charts, upper, options.padding as f64, token)?,
        None => 0.,
    };
    let shape_refs: Vec<_> = shapes.iter().collect();
    let job = Search {
        shapes: &shape_refs,
        obstacles,
        options,
        dimensions,
        gap,
        border,
        start,
        cancel: token,
        irregular,
    };
    let side = shapes[0].size.x;
    let grid = shapes
        .iter()
        .all(|s| (s.size - DVec2::splat(side)).abs().max_element() < side * 1e-11 && s.solid());
    if plan.is_none() && (charts.len() == 1 || grid) {
        let (scale, placements, method) = if charts.len() == 1 {
            (upper, job.single_chart(upper), PackMethod::SingleChart)
        } else {
            let (scale, placements) = job.square_grid(side)?;
            result.upper_bound_reason = UpperBoundReason::SquareGrid;
            result.limiting_chart = None;
            (scale, placements, PackMethod::SquareGrid)
        };
        let fill = verify_float32_layout(charts, &placements, options, border_px as f64, token)?
            .ok_or(UvError::NoValidLayout)?;
        upper = scale;
        result.attempts = 1;
        result.completed = 1;
        result.stop_reason = StopReason::Bound;
        result.accept(&job, scale, fill, placements, method);
    } else {
        job.search(charts, plan, lower, upper, &mut result)?;
    }
    check_cancel(token)?;
    if result.placements.is_empty() {
        return Err(LayoutError {
            chart: result.limiting_chart,
            ..UvError::NoValidLayout.into()
        });
    }
    // Include any final subpixel increase from normalized Float32 rounding.
    result.upper_bound_percent = (percent * upper * upper + pinned * 100. / (image.x * image.y))
        .min(100.)
        .max(result.fill_percent);
    result.record_time(&job);
    Ok(result)
}
