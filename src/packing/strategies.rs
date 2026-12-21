//! Shelf warm start, maximal free rectangles, and rasterized contour nesting.
use super::{
    PackOptions,
    profile::{
        ColumnBands, ColumnProfile, Raster, closest_cavity_y, find_cavity_y, merge_interval,
        skyline_clearance,
    },
    shape::PreparedChart,
};
use crate::types::{PackMethod, Placement, RotationMode};
use glam::DVec2;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

pub(super) type Candidate = (Vec<Placement>, Vec<usize>, PackMethod);
pub(super) const MAX_RECTS_LIMIT: usize = 256;
// Bound the number of column positions visited per orientation for big jobs.
const LARGE_ATLAS: usize = 3072;
const SKYLINE_PROBES: usize = 4;
const COLUMN_PROBES: usize = 448;
struct SearchProfile {
    columns: usize,
    stride: usize,
    cavity_stride: usize,
    max_cavity_width: usize,
    skyline_only: bool,
}
impl SearchProfile {
    const OUTLINE: Self = Self {
        columns: 2048,
        stride: 4,
        cavity_stride: 4,
        max_cavity_width: usize::MAX,
        skyline_only: false,
    };
    const LARGE: Self = Self {
        cavity_stride: 16,
        max_cavity_width: 80,
        ..Self::OUTLINE
    };
    const QUICK: Self = Self {
        skyline_only: true,
        ..Self::LARGE
    };

    fn select(count: usize, sequence: usize, outline: bool) -> Self {
        if count >= LARGE_ATLAS {
            let coarse = sequence % 2 == 1;
            if sequence <= SKYLINE_PROBES {
                return Self {
                    stride: if coarse { 8 } else { 2 },
                    ..Self::QUICK
                };
            }
            // Limit cavity queries to roughly 64-96 positions per shape.
            // Fine rasters can use a wider stride and still refine locally.
            return if coarse {
                Self {
                    columns: 1536,
                    stride: 2,
                    ..Self::LARGE
                }
            } else {
                Self {
                    cavity_stride: 32,
                    ..Self::LARGE
                }
            };
        }
        if outline {
            return Self::OUTLINE;
        }
        // Vary the raster pitch to avoid locking thin gaps to a single grid.
        // Small jobs can afford to inspect every column and cavity.
        const RESOLUTIONS: [usize; 5] = [768, 1024, 1280, 1536, 2048];
        let columns = RESOLUTIONS[sequence % RESOLUTIONS.len()];
        if count <= 64 {
            return Self {
                columns,
                stride: 1,
                cavity_stride: 1,
                ..Self::OUTLINE
            };
        }
        Self {
            columns,
            stride: (columns / COLUMN_PROBES).max(1),
            ..Self::OUTLINE
        }
    }
}

pub(super) struct Obstacle {
    pub shape: PreparedChart,
    pub min: DVec2,
}

#[derive(Clone, Copy)]
pub(super) struct Search<'a> {
    pub irregular: bool,
    pub shapes: &'a [&'a PreparedChart],
    pub obstacles: &'a [Obstacle],
    pub options: &'a PackOptions,
    pub start: Instant,
    pub cancel: &'a AtomicBool,
    pub dimensions: DVec2,
    pub gap: f64,
    pub border: f64,
}
impl Search<'_> {
    // Prioritize bounding area on larger sets, where a hollow outline
    // placed too late can exclude every otherwise feasible solution.
    pub fn outline_probe(&self, sequence: usize) -> bool {
        self.irregular
            && self.shapes.len() >= 512
            && sequence <= self.options.workers
            && sequence % 2 == 1
    }
    /// Use a short scale sweep for cheap skyline probes and an independent
    /// one for bounding-area order. All other lanes use adaptive search.
    pub fn initial_scale_fraction(&self, sequence: usize, batch: usize) -> Option<f64> {
        if self.shapes.len() >= LARGE_ATLAS && sequence <= SKYLINE_PROBES {
            // Span conservative to dense proposals in four equal steps.
            const START: f64 = 0.65;
            const END: f64 = 0.80;
            let t = sequence.saturating_sub(1) as f64 / (SKYLINE_PROBES - 1) as f64;
            Some(START + (END - START) * t)
        } else if self.outline_probe(sequence) && batch >= 4 {
            let t = (sequence / 2) as f64 / (batch / 2) as f64;
            Some(0.65 + 0.15 * t)
        } else {
            None
        }
    }
    pub fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
            || self.start.elapsed().as_secs_f64() >= self.options.max_seconds
    }
    pub fn pack_shelf(&self, scale: f64) -> Option<(Vec<Placement>, Vec<usize>)> {
        if !self.obstacles.is_empty() {
            return None;
        }
        let mut order: Vec<_> = (0..self.shapes.len()).collect();
        let extent = |i: usize| {
            let shape = self.shapes[i].size * scale;
            let turn = usize::from(
                self.shapes[i].rotation != RotationMode::Fixed
                    && (shape.x + self.gap > self.dimensions.x
                        || (shape.y > shape.x && shape.y + self.gap <= self.dimensions.x)),
            );
            (
                turn,
                if turn == 0 {
                    shape
                } else {
                    DVec2::new(shape.y, shape.x)
                },
            )
        };
        order.sort_unstable_by(|&a, &b| extent(b).1.y.total_cmp(&extent(a).1.y).then(a.cmp(&b)));
        let mut out = vec![Placement::default(); order.len()];
        let (mut x, mut y, mut row) = (0., 0., 0.);
        for &i in &order {
            let (turn, shape) = extent(i);
            if x + shape.x + self.gap > self.dimensions.x {
                x = 0.;
                y += row;
                row = 0.
            }
            if x + shape.x + self.gap > self.dimensions.x
                || y + shape.y + self.gap > self.dimensions.y
            {
                return None;
            }
            if x == 0. {
                row = shape.y + self.gap
            }
            out[i] =
                self.shapes[i].place(turn, scale, DVec2::new(x, y) + DVec2::splat(self.border));
            x += shape.x + self.gap;
        }
        Some((out, order))
    }
    // Maximal free rectangles. Overlapping free regions are intentional.
    fn pack_max_rects(&self, scale: f64, order: &[usize], mode: usize) -> Option<Vec<Placement>> {
        let mut free = vec![(DVec2::ZERO, self.dimensions)];
        let mut next = Vec::new();
        let mut out = vec![Placement::default(); order.len()];
        for &i in order {
            if self.stopped() || free.len() > 2048 {
                return None;
            }
            let shape = self.shapes[i];
            let size = shape.size * scale + DVec2::splat(self.gap);
            let mut best = f64::INFINITY;
            let mut candidate = None;
            for &(lo, hi) in &free {
                for turn in 0..=usize::from(shape.rotation != RotationMode::Fixed) {
                    let d = if turn == 0 {
                        size
                    } else {
                        DVec2::new(size.y, size.x)
                    };
                    let left = hi - lo - d;
                    if left.min_element() < -1e-8 {
                        continue;
                    }
                    let metric = match mode % 3 {
                        0 => left.min_element() + left.max_element() * 1e-5,
                        1 => (hi.x - lo.x) * (hi.y - lo.y),
                        _ => lo.y + d.y + lo.x * 1e-4,
                    };
                    if metric < best {
                        best = metric;
                        candidate = Some((lo, lo + d, turn))
                    }
                }
            }
            let (a, b, turn) = candidate?;
            out[i] = shape.place(turn, scale, a + DVec2::splat(self.border));
            next.clear();
            for (l, h) in free.drain(..) {
                if a.cmpge(h).any() || b.cmple(l).any() {
                    next.push((l, h));
                    continue;
                }
                if a.x > l.x {
                    next.push((l, DVec2::new(a.x, h.y)))
                }
                if a.y > l.y {
                    next.push((l, DVec2::new(h.x, a.y)))
                }
                if b.x < h.x {
                    next.push((DVec2::new(b.x, l.y), h))
                }
                if b.y < h.y {
                    next.push((DVec2::new(l.x, b.y), h))
                }
            }
            for &(l, h) in &next {
                if free
                    .iter()
                    .any(|&(u, v)| l.cmpge(u).all() && h.cmple(v).all())
                {
                    continue;
                }
                free.retain(|&(u, v)| !(u.cmpge(l).all() && v.cmple(h).all()));
                free.push((l, h));
            }
        }
        Some(out)
    }
    pub fn attempt(
        &self,
        sequence: usize,
        scale: f64,
        previous: Option<&[usize]>,
    ) -> Option<Candidate> {
        let shapes = self.shapes;
        let chart_count = shapes.len();
        let mut rand = (self.options.seed as u64)
            .wrapping_add(0x9e3779b97f4a7c15u64.wrapping_mul(sequence as u64 + 1));
        let mut rng = || {
            rand ^= rand << 13;
            rand ^= rand >> 7;
            rand ^= rand << 17;
            (rand >> 11) as f64 / (1u64 << 53) as f64
        };

        // Large hollow outlines can be impossible to place when ordered by
        // triangle area. Reserve initial probes for their bounding area.
        let outline = self.outline_probe(sequence);
        let mode = if outline { 3 } else { sequence % 6 };
        let mut order: Vec<_> = (0..chart_count).collect();
        if let Some(old) = previous.filter(|_| !sequence.is_multiple_of(4) && sequence % 4 != 1) {
            order.copy_from_slice(old);
            for _ in 0..(chart_count / 25).max(1) {
                let i = (rng() * chart_count as f64) as usize;
                let j = (i + (rng() * 16.) as usize).min(chart_count - 1);
                if sequence % 4 == 2 {
                    order.swap(i, j)
                } else {
                    order[i..=j].rotate_right(1)
                }
            }
        } else {
            let key: Vec<_> = shapes
                .iter()
                .map(|shape| {
                    let (long, short) = (shape.size.max_element(), shape.size.min_element());
                    let priority = match mode {
                        0 => long,
                        1 => shape.area.sqrt(),
                        2 => long + short,
                        3 => (long * short).sqrt(),
                        4 => short + 0.3 * long,
                        _ => long + 0.2 * short,
                    };
                    priority
                        * (1.
                            + if sequence < 6 || outline {
                                0.
                            } else {
                                rng() * 0.12
                            })
                })
                .collect();
            order.sort_unstable_by(|&a, &b| key[b].total_cmp(&key[a]).then(a.cmp(&b)));
        }
        if self.obstacles.is_empty()
            && chart_count <= MAX_RECTS_LIMIT
            && (!self.irregular || sequence.is_multiple_of(8))
        {
            return self
                .pack_max_rects(scale, &order, mode)
                .map(|out| (out, order, PackMethod::MaxRects));
        }
        self.pack_contours(scale, order, sequence, outline, &[])
    }
    pub fn attempt_near(
        &self,
        scale: f64,
        sequence: usize,
        targets: &[Vec<DVec2>],
    ) -> Option<Candidate> {
        let mut order: Vec<_> = (0..self.shapes.len()).collect();
        order.sort_by(|&a, &b| self.shapes[b].area.total_cmp(&self.shapes[a].area));
        self.pack_contours(scale, order, sequence, false, targets)
    }
    fn pack_contours(
        &self,
        scale: f64,
        order: Vec<usize>,
        sequence: usize,
        outline: bool,
        targets: &[Vec<DVec2>],
    ) -> Option<Candidate> {
        let shapes = self.shapes;
        let chart_count = shapes.len();
        let mut out = vec![Placement::default(); chart_count];
        let search_profile = SearchProfile::select(chart_count, sequence, outline);
        let cells = if !targets.is_empty() && chart_count <= 64 {
            if sequence == 0 { 4096 } else { 2048 }
        } else {
            search_profile.columns
        };
        let pitch = self.dimensions.x / cells as f64;
        let mut top = vec![0.; cells];
        let mut columns = vec![ColumnBands::new(); cells];
        let mut free_height = vec![0f64; cells];
        let mut profiles: [ColumnProfile; 4] = Default::default();
        let bias = match if outline { 0 } else { sequence % 4 } {
            0 => 0.00001,
            1 => 0.035,
            2 => 0.15,
            _ => 0.005,
        } * self.dimensions.y
            / cells as f64;
        let contours = !self.options.boxes_only;
        // Seed large atlases with skyline-only contour passes before paying
        // for cavity tracking. They produce a useful result even in short runs.
        let pinned = !self.obstacles.is_empty();
        let quick = search_profile.skyline_only && !pinned;
        let holes = (contours && !quick) || pinned || !targets.is_empty();
        let grid = Raster {
            pitch,
            gap: self.gap,
            boxes: !contours,
        };
        if pinned {
            let mut profile = ColumnProfile::default();
            for obstacle in self.obstacles {
                if self.stopped() {
                    return None;
                }
                let pos = (obstacle.min - DVec2::splat(self.border)).max(DVec2::ZERO);
                let x = (pos.x / pitch).floor() as usize;
                if x >= cells {
                    return None;
                }
                profile.raster(
                    &obstacle.shape,
                    0,
                    1.,
                    grid,
                    (pos.x - x as f64 * pitch).max(0.),
                );
                if profile.low.is_empty() {
                    return None;
                }
                for (column, bands) in columns[x..].iter_mut().zip(&profile.bands) {
                    for &(lo, hi) in bands {
                        merge_interval(column, lo + pos.y, hi + pos.y);
                    }
                }
            }
            for (i, column) in columns.iter().enumerate() {
                top[i] = column.last().map_or(0., |b| b.1);
                free_height[i] = largest_gap(column);
            }
        }
        let mut cache = std::collections::HashMap::new();
        for (done, &i) in order.iter().enumerate() {
            if done % 8 == 0 && self.stopped() {
                return None;
            }
            let shape = shapes[i];
            let rect = !contours || shape.solid();
            let target = targets.get(i).filter(|v| !v.is_empty());
            let turns = if shape.rotation == RotationMode::Fixed {
                1
            } else if rect && target.is_none() {
                2
            } else {
                4
            };
            let mut score = f64::INFINITY;
            let mut best = (usize::MAX, 0, 0.);
            // Repeated dimensions share rectangle profiles in this pass.
            let orientations =
                if rect && cache.len() < 256 && shape.size.max_element() * scale < 128. * pitch {
                    cache
                        .entry((shape.size.x.to_bits(), shape.size.y.to_bits(), turns))
                        .or_insert_with(|| {
                            let mut r: [ColumnProfile; 4] = Default::default();
                            for (turn, profile) in r.iter_mut().take(turns).enumerate() {
                                profile.raster(shape, turn, scale, grid, 0.)
                            }
                            r
                        })
                } else {
                    for (turn, profile) in profiles.iter_mut().take(turns).enumerate() {
                        profile.raster(shape, turn, scale, grid, 0.)
                    }
                    &mut profiles
                };
            for (turn, profile) in orientations.iter().take(turns).enumerate() {
                let count = profile.low.len();
                if count == 0 || count > cells || profile.height > self.dimensions.y + 1e-8 {
                    continue;
                }
                let last = cells - count;
                let step = if done == 0 && !pinned {
                    last + 1
                } else {
                    search_profile.stride
                };
                if let Some(target) = target {
                    // For a fixed orientation, mean squared corner motion is
                    // a constant plus distance squared from the best translation.
                    // Position and turn both count, even for a solid rectangle.
                    let (preferred, cost) = movement_cost(shape, target, turn, scale, self.border);
                    let max_y = (self.dimensions.y - profile.height).max(0.);
                    let origin = (preferred.x / pitch).round().clamp(0., last as f64) as usize;
                    for x in std::iter::once(origin)
                        .chain((0..=last).step_by(search_profile.stride))
                        .chain(std::iter::once(last))
                    {
                        let dx = x as f64 * pitch - preferred.x;
                        let base = dx * dx + cost;
                        if base >= score {
                            continue;
                        }
                        if let Some(y) =
                            closest_cavity_y(&columns[x..x + count], profile, preferred.y, max_y)
                        {
                            let delta = y - preferred.y;
                            let movement = base + delta * delta;
                            if movement < score {
                                score = movement;
                                best = (turn, x, y)
                            }
                        }
                    }
                    continue;
                }
                let pivot = count / 2;
                let depth = profile.bands[pivot].first().map_or(0., |v| v.1 - v.0);
                let test = |x: usize, score: &mut f64, best: &mut (usize, usize, f64)| {
                    let base = profile.height + x as f64 * bias;
                    let limit = (self.dimensions.y - profile.height + 1e-8).min(*score - base);
                    if limit <= 0. {
                        return;
                    }
                    let mut y = if top[x + pivot] - profile.low[pivot] < limit {
                        skyline_clearance(&top[x..x + count], &profile.low, limit)
                    } else {
                        f64::INFINITY
                    };
                    if holes
                        && free_height[x + pivot] >= depth
                        && y > 0.
                        && (pinned || count <= search_profile.max_cavity_width)
                        && (x == 0
                            || x == last
                            || x.is_multiple_of(search_profile.cavity_stride)
                            || (chart_count <= 512 && columns[x].len() > columns[x - 1].len()))
                    {
                        let cap = limit.min(y);
                        let mut bottom: f64 = 0.;
                        for j in (0..count).step_by((count / 8).max(1)) {
                            let z = x + j;
                            let h = if profile.bands[j]
                                .first()
                                .is_some_and(|b| b.1 - b.0 > free_height[z] + 1e-8)
                            {
                                top[z]
                            } else {
                                columns[z]
                                    .first()
                                    .filter(|b| b.0 < 1e-9)
                                    .map_or(0., |b| b.1)
                            };
                            bottom = bottom.max(h - profile.low[j]);
                            if bottom >= cap {
                                break;
                            }
                        }
                        if bottom < cap {
                            y = y.min(find_cavity_y(&columns[x..x + count], profile, cap, bottom))
                        }
                    }
                    if y < limit {
                        *score = y + base;
                        *best = (turn, x, y)
                    }
                };
                for x in (0..=last).step_by(step).chain(std::iter::once(last)) {
                    test(x, &mut score, &mut best)
                }
                // Revisit the selected column at full resolution. A coarse stride can
                // leave a long, narrow sliver unusable for the next chart.
                if !quick && (done > 0 || pinned) && best.0 == turn && step > 1 {
                    let near = best.1;
                    for x in near.saturating_sub(step - 1)..=(near + step - 1).min(last) {
                        if x != near {
                            test(x, &mut score, &mut best)
                        }
                    }
                }
            }
            if !score.is_finite() {
                return None;
            }
            let (turn, x, y) = best;
            out[i] = shape.place(
                turn,
                scale,
                DVec2::new(x as f64 * pitch, y) + DVec2::splat(self.border),
            );
            for (j, bands) in orientations[turn].bands.iter().enumerate() {
                let z = x + j;
                if let Some(&(_, high)) = bands.last() {
                    top[z] = top[z].max(high + y);
                    if holes {
                        for &(low, high) in bands {
                            merge_interval(&mut columns[z], low + y, high + y);
                        }
                        // Recompute the largest free gap once per updated column.
                        free_height[z] = largest_gap(&columns[z]);
                    }
                }
            }
        }
        Some((
            out,
            order,
            if contours {
                PackMethod::Contours
            } else {
                PackMethod::Boxes
            },
        ))
    }
}

fn movement_cost(
    shape: &PreparedChart,
    target: &[DVec2],
    turn: usize,
    scale: f64,
    border: f64,
) -> (DVec2, f64) {
    debug_assert_eq!(shape.points.len(), target.len());
    let rot = [DVec2::X, DVec2::Y, DVec2::NEG_X, DVec2::NEG_Y][turn];
    let size = shape.size;
    let shift = [
        DVec2::ZERO,
        DVec2::new(size.y, 0.),
        size,
        DVec2::new(0., size.x),
    ][turn];
    let mut mean = DVec2::ZERO;
    let mut sum = 0.;
    for (i, (&p, &q)) in shape.points.iter().zip(target).enumerate() {
        let d = q - (rot.rotate(p) + shift) * scale - DVec2::splat(border);
        let delta = d - mean;
        mean += delta / (i + 1) as f64;
        sum += delta.dot(d - mean);
    }
    (mean, sum / target.len() as f64)
}

fn largest_gap(column: &ColumnBands) -> f64 {
    let mut last = 0.;
    let mut largest: f64 = 0.;
    for &(low, high) in column {
        largest = largest.max(low - last);
        last = high;
    }
    largest
}
