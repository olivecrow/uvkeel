//! Refine only an existing chart. Keep corner identity across cuts, use the
//! unwrap solver's metric gradients and Poisson preconditioner, never re-chart.
mod locks;
use super::{solver, topology::Face};
use crate::{
    MAX_TRIANGLES, check_cancel,
    error::{Result, UvError},
    quality::{Limits, differential},
    validation::{self, UvTriangle, ValidationOptions},
};
use glam::{DVec2, DVec3};
pub use locks::{ChartLocks, VertexLock, vertex_locks};
use std::{sync::atomic::AtomicBool, time::Instant};

#[derive(Debug, Clone, Copy)]
pub struct RelaxFace {
    pub positions: [DVec3; 3],
    pub points: [DVec2; 3],
    pub vertices: [u32; 3],
    pub weld: Option<[u32; 3]>,
    pub material: u32,
    /// Edge bits run from corner k to (k+1)%3. Pin both sides of explicit cuts.
    pub seams: u8,
    pub pins: u8,
    pub soft: u8,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Boundary {
    Fixed,
    Soft,
    Free,
}
#[derive(Debug, Clone, Copy)]
pub struct RelaxOptions {
    pub boundary: Boundary,
    pub lock_material_boundaries: bool,
    pub boundary_weight: f64,
    pub preserve_direction: bool,
    pub iterations: usize,
    pub stop_when_met: bool,
    pub deadline: Option<Instant>,
    pub limits: Limits,
    pub area_tolerance: f64,
    /// Round movable corners to normalized Float32 before the acceptance audit.
    pub resolution: Option<DVec2>,
}
impl Default for RelaxOptions {
    fn default() -> Self {
        Self {
            boundary: Boundary::Fixed,
            lock_material_boundaries: true,
            boundary_weight: 0.18,
            preserve_direction: true,
            iterations: 128,
            stop_when_met: false,
            deadline: None,
            limits: Limits::default(),
            area_tolerance: 0.0001,
            resolution: None,
        }
    }
}
#[derive(Debug)]
pub struct RelaxResult {
    pub points: Option<Vec<[DVec2; 3]>>,
    pub iterations: usize,
    pub projection_steps: usize,
    pub direction_delta_deg: f64,
    pub fixed_vertices: usize,
    pub soft_vertices: usize,
    pub reason: &'static str,
}

struct Element {
    ids: [usize; 3],
    face: Face,
    g: [DVec2; 3],
}
struct Vertex {
    fixed: bool,
    boundary: bool,
    spring: f64,
}
struct System {
    elements: Vec<Element>,
    vertices: Vec<Vertex>,
    original: Vec<DVec2>,
    density: f64,
    origin: DVec2,
    surface: f64,
}
impl System {
    fn build(input: &[RelaxFace], opts: &RelaxOptions, token: &AtomicBool) -> Result<Self> {
        let locks = vertex_locks(input, opts, token)?;
        let mut original = Vec::with_capacity(locks.vertices.len());
        let vertices = locks
            .vertices
            .into_iter()
            .map(|v| Vertex {
                fixed: v.is_fixed(),
                boundary: v.boundary,
                spring: if v.soft {
                    0.5 * opts.boundary_weight
                } else {
                    0.
                },
            })
            .collect();
        let mut elements = Vec::with_capacity(input.len());
        let mut surface = 0.;
        let mut uv = 0.;
        for (tri, ids) in input.iter().zip(locks.faces) {
            let face = Face::new(tri.positions)?;
            for (id, point) in ids.into_iter().zip(tri.points) {
                if id == original.len() {
                    original.push(point);
                }
            }
            let [a, b, c] = tri.points;
            surface += face.area;
            uv += (b - a).perp_dot(c - a) * 0.5;
            elements.push(Element {
                ids,
                g: solver::metric_gradients(&face),
                face,
            });
        }
        let density = (uv / surface).sqrt();
        let origin = original.iter().copied().sum::<DVec2>() / (original.len() as f64);
        if !origin.is_finite() || !density.is_finite() || density <= 0. {
            return Err(UvError::InvalidInput);
        }
        for p in &mut original {
            *p = (*p - origin) / density
        }
        Ok(Self {
            elements,
            vertices,
            original,
            density,
            origin,
            surface,
        })
    }

    // Conformal energy is (ratio + 1/ratio)/2. A squared log area term
    // discourages density drift, with a continuation penalty on the worst tail.
    fn energy(
        &self,
        x: &[DVec2],
        barrier: f64,
        target: f64,
        area_cap: f64,
        mut deriv: Option<(&mut [DVec2], &mut [f64])>,
    ) -> f64 {
        let mut sum = 0.;
        if let Some((grad, diag)) = &mut deriv {
            grad.fill(DVec2::ZERO);
            diag.fill(0.)
        }
        for e in &self.elements {
            let [a, b, c] = e.ids.map(|i| x[i]);
            let u = (b - a) * e.face.inv_len;
            let v = (c - a - u * e.face.local.x) / e.face.local.y;
            let det = u.perp_dot(v);
            if det <= 0. || !det.is_finite() {
                return f64::INFINITY;
            }
            let h = (u.length_squared() + v.length_squared()) / (2. * det);
            let excess = (h - target).max(0.);
            let log = det.ln();
            let spill = (log.abs() - area_cap).max(0.);
            let penalty = barrier * 0.06;
            sum += e.face.area
                * (h - 1.
                    + 0.0775 * log * log
                    + 0.5 * barrier * excess * excess
                    + 0.5 * penalty * spill * spill);
            if let Some((grad, diag)) = &mut deriv {
                let weight = 1. + barrier * excess;
                let w = e.face.area * weight / det;
                let z = h - (0.155 * log + penalty * spill * log.signum()) / weight;
                let du = (u + v.perp() * z) * w;
                let dv = (v - u.perp() * z) * w;
                for (&i, g) in e.ids.iter().zip(e.g) {
                    grad[i] += du * g.x + dv * g.y;
                    diag[i] += w
                        * (h * h + if spill > 0. { penalty / weight } else { 0. })
                        * g.length_squared();
                }
            }
        }
        for (i, v) in self.vertices.iter().enumerate() {
            if v.spring > 0. {
                let d = x[i] - self.original[i];
                sum += 0.5 * v.spring * d.length_squared();
                if let Some((grad, diag)) = &mut deriv {
                    grad[i] += v.spring * d;
                    diag[i] += v.spring;
                }
            }
        }
        sum
    }

    // Remove net rotation in a least-squares frame using only movable DOFs.
    // Project area corrections into the same null space. With a fixed boundary
    // the signed area is invariant, even if every interior point moves.
    fn project(&self, x: &mut [DVec2], preserve: bool) -> bool {
        let weight = if preserve {
            self.original
                .iter()
                .zip(&self.vertices)
                .filter(|(_, v)| !v.fixed)
                .map(|(p, _)| p.length_squared())
                .sum::<f64>()
        } else {
            0.
        };
        if self.vertices.iter().all(|v| !v.fixed) {
            let mut cross = 0.;
            let mut dot = 0.;
            let mut area = 0.;
            for (&a, &b) in self.original.iter().zip(x.iter()) {
                cross += a.perp_dot(b);
                dot += a.dot(b);
            }
            for e in &self.elements {
                let [a, b, c] = e.ids.map(|i| x[i]);
                area += (b - a).perp_dot(c - a) * 0.5;
            }
            if area <= 0. {
                return false;
            }
            let rot = if preserve {
                DVec2::new(dot, -cross).normalize_or_zero()
            } else {
                DVec2::X
            };
            let scale = rot * (self.surface / area).sqrt();
            for p in x {
                *p = scale.rotate(*p)
            }
            return true;
        }
        let orient = |v: &mut [DVec2]| {
            if weight > 0. {
                let angle = self
                    .original
                    .iter()
                    .zip(v.iter())
                    .map(|(&p, &q)| p.perp_dot(q))
                    .sum::<f64>()
                    / weight;
                for (i, p) in v.iter_mut().enumerate() {
                    if !self.vertices[i].fixed {
                        *p -= self.original[i].perp() * angle
                    }
                }
            }
        };
        orient(x);
        if self.vertices.iter().any(|v| v.boundary && !v.fixed) {
            let mut grad = vec![DVec2::ZERO; x.len()];
            for _ in 0..6 {
                grad.fill(DVec2::ZERO);
                let mut area = 0.;
                for e in &self.elements {
                    let [a, b, c] = e.ids.map(|i| x[i]);
                    area += (b - a).perp_dot(c - a) * 0.5;
                    for (&i, d) in e.ids.iter().zip([c - b, a - c, b - a]) {
                        if !self.vertices[i].fixed {
                            grad[i] += d.perp() * 0.5
                        }
                    }
                }
                if (area - self.surface).abs() < 1e-12 * self.surface {
                    break;
                }
                orient(&mut grad);
                let norm = grad.iter().map(|p| p.length_squared()).sum::<f64>();
                if norm == 0. {
                    break;
                }
                let delta = (self.surface - area) / norm;
                for (p, &g) in x.iter_mut().zip(&grad) {
                    *p += delta * g
                }
            }
        }
        !preserve
            || self
                .original
                .iter()
                .zip(x)
                .map(|(&p, &mut q)| p.dot(q))
                .sum::<f64>()
                > 0.
    }
    // Correct local area outliers by constrained projections on the signed
    // triangle areas. Shared vertices accumulate corrections from both sides.
    fn constrain_areas(&self, x: &mut [DVec2], cap: f64) {
        for e in &self.elements {
            let [a, b, c] = e.ids.map(|i| x[i]);
            let det = (b - a).perp_dot(c - a);
            let target = det.clamp(2. * e.face.area / cap, 2. * e.face.area * cap);
            if target == det {
                continue;
            }
            let g = [(c - b).perp(), (a - c).perp(), (b - a).perp()];
            let mut norm = 0.;
            for (&i, v) in e.ids.iter().zip(g) {
                if !self.vertices[i].fixed {
                    norm += v.length_squared()
                }
            }
            if norm > 0. {
                let delta = (target - det) / norm;
                for (&i, v) in e.ids.iter().zip(g) {
                    if !self.vertices[i].fixed {
                        x[i] += v * delta
                    }
                }
            }
        }
    }
    fn export(&self, x: &[DVec2], input: &[RelaxFace], opts: &RelaxOptions) -> Vec<[DVec2; 3]> {
        self.elements
            .iter()
            .zip(input)
            .map(|(e, t)| {
                std::array::from_fn(|k| {
                    let i = e.ids[k];
                    if self.vertices[i].fixed {
                        return t.points[k];
                    }
                    let p = x[i] * self.density + self.origin;
                    opts.resolution
                        .map_or(p, |scale| (p / scale).as_vec2().as_dvec2() * scale)
                })
            })
            .collect()
    }
    fn score(&self, uv: &[[DVec2; 3]], limits: Limits) -> Option<Score> {
        let mut area = 0.;
        for &p in uv {
            let det = (p[1] - p[0]).perp_dot(p[2] - p[0]);
            if det <= 0. || !det.is_finite() || validation::collapsed(p, det) {
                return None;
            }
            area += det * 0.5;
        }
        let mut s = Score {
            area,
            ..Default::default()
        };
        let density = (area / self.surface).sqrt();
        for (e, &t) in self.elements.iter().zip(uv) {
            let d = differential(&e.face, t, density);
            let a = e.face.area;
            let r = d.axis_ratio;
            s.max = s.max.max(r);
            s.linear = s.linear.max(d.linear());
            s.area_distortion = s.area_distortion.max(d.area());
            s.error += a * (0.5 * (r + r.recip()) - 1. + 0.0775 * d.area_scale.ln().powi(2));
            for (i, violated) in [
                r > limits.axis,
                d.linear() > limits.linear,
                d.area() > limits.area,
                d.exceeds(limits),
            ]
            .into_iter()
            .enumerate()
            {
                if violated {
                    s.over[i] += a
                }
            }
        }
        Some(s)
    }
}
#[derive(Default)]
struct Score {
    area: f64,
    max: f64,
    linear: f64,
    area_distortion: f64,
    error: f64,
    over: [f64; 4],
}
impl Score {
    fn improves(&self, old: &Self, opts: &RelaxOptions) -> bool {
        let eps = 1. + 1e-9;
        (self.area / old.area - 1.).abs() <= opts.area_tolerance
            && self.error < old.error
            && self.max <= old.max * eps
            && self.linear <= old.linear * eps
            && self.area_distortion <= old.area_distortion * eps
            && self.over.iter().zip(old.over).all(|(&v, b)| v <= b * eps)
    }
}
/// All faces belong to one chart. Points use local units or pixels.
/// Return None instead of accepting an unsafe or non-improving edit.
pub fn relax_chart(
    input: &[RelaxFace],
    opts: &RelaxOptions,
    token: &AtomicBool,
) -> Result<RelaxResult> {
    check_cancel(token)?;
    if !(1..=MAX_TRIANGLES).contains(&input.len())
        || opts.iterations == 0
        || !opts.boundary_weight.is_finite()
        || opts.boundary_weight <= 0.
        || !(0.0..=1.).contains(&opts.area_tolerance)
        || [opts.limits.axis, opts.limits.linear, opts.limits.area]
            .iter()
            .any(|v| v.is_nan() || *v < 1.)
        || opts
            .resolution
            .is_some_and(|v| !v.is_finite() || v.min_element() <= 0.)
    {
        return Err(UvError::InvalidInput);
    }
    // A uniformly mirrored island can be optimized in a reflected frame.
    // Reflect it back before publishing so every input winding survives.
    if input.iter().all(|t| {
        let [a, b, c] = t.points;
        (b - a).perp_dot(c - a) < 0.
    }) {
        let mirror = |v: DVec2| DVec2::new(v.x, -v.y);
        let reflected: Vec<_> = input
            .iter()
            .map(|f| RelaxFace {
                points: f.points.map(mirror),
                ..*f
            })
            .collect();
        let mut result = relax_chart(&reflected, opts, token)?;
        if let Some(tris) = &mut result.points {
            for tri in tris {
                *tri = tri.map(mirror)
            }
        }
        result.direction_delta_deg = -result.direction_delta_deg;
        return Ok(result);
    }
    let mut out = RelaxResult {
        points: None,
        iterations: 0,
        projection_steps: 0,
        direction_delta_deg: 0.,
        fixed_vertices: 0,
        soft_vertices: 0,
        reason: "invalid_input_uv",
    };
    let initial: Vec<_> = input.iter().map(|t| t.points).collect();
    if initial
        .iter()
        .any(|&[a, b, c]| (b - a).perp_dot(c - a) <= 0.)
    {
        return Ok(out);
    }
    let sys = System::build(input, opts, token)?;
    let Some(before) = sys.score(&initial, opts.limits) else {
        return Ok(out);
    };
    let n = sys.original.len();
    out.fixed_vertices = sys.vertices.iter().filter(|v| v.fixed).count();
    out.soft_vertices = sys.vertices.iter().filter(|v| v.spring > 0.).count();
    if out.fixed_vertices == n || before.error <= sys.surface * 1e-14 {
        out.reason = if out.fixed_vertices == n {
            "all_fixed"
        } else {
            "already_isometric"
        };
        return Ok(out);
    }
    if opts.stop_when_met && before.over[3] == 0. {
        out.reason = "within_limits";
        return Ok(out);
    }
    // A short, complete continuation cycle can settle most charts. Only
    // unresolved ones get a longer solve. Both count against the same cap.
    if opts.stop_when_met && opts.iterations > 256 {
        let quick = RelaxOptions {
            iterations: 128,
            ..*opts
        };
        let mut first = optimize(input, &sys, &before, &quick, token, out)?;
        if first
            .points
            .as_ref()
            .and_then(|uv| sys.score(uv, opts.limits))
            .is_some_and(|v| v.over[3] == 0.)
            || opts.deadline.is_some_and(|v| Instant::now() >= v)
        {
            return Ok(first);
        }
        let remaining = RelaxOptions {
            iterations: opts.iterations - first.iterations,
            ..*opts
        };
        let mut second = optimize(
            input,
            &sys,
            &before,
            &remaining,
            token,
            RelaxResult {
                points: None,
                iterations: 0,
                projection_steps: 0,
                direction_delta_deg: 0.,
                ..first
            },
        )?;
        second.iterations += first.iterations;
        second.projection_steps += first.projection_steps;
        if let Some(a) = first
            .points
            .as_ref()
            .and_then(|uv| sys.score(uv, opts.limits))
            && second
                .points
                .as_ref()
                .and_then(|uv| sys.score(uv, opts.limits))
                .is_none_or(|b| {
                    b.over[3] > a.over[3] || (b.over[3] == a.over[3] && b.error >= a.error)
                })
        {
            first.iterations = second.iterations;
            first.projection_steps = second.projection_steps;
            return Ok(first);
        }
        return Ok(second);
    }
    optimize(input, &sys, &before, opts, token, out)
}
fn optimize(
    input: &[RelaxFace],
    sys: &System,
    before: &Score,
    opts: &RelaxOptions,
    token: &AtomicBool,
    mut out: RelaxResult,
) -> Result<RelaxResult> {
    let n = sys.original.len();
    let mut x = sys.original.clone();
    let mut trial = x.clone();
    let mut grad = vec![DVec2::ZERO; n];
    let mut diag = vec![0.; n];
    let mut step: f64 = 0.52;
    let goal = 1. + 0.6 * (opts.limits.axis - 1.).min(0.5);
    let target = 0.5 * (goal + goal.recip());
    let area_cap = 0.90 * before.area_distortion.ln().min(opts.limits.area.ln());
    out.reason = "no_improvement";
    for it in 0..opts.iterations {
        check_cancel(token)?;
        if opts.deadline.is_some_and(|v| Instant::now() >= v) {
            out.reason = "time_limit";
            break;
        }
        let progress = it as f64 / opts.iterations as f64;
        let barrier = if progress < 0.5 {
            0.
        } else if progress < 0.78 {
            95.
        } else {
            650.
        };
        let prev = sys.energy(&x, barrier, target, area_cap, Some((&mut grad, &mut diag)));
        if !prev.is_finite() {
            break;
        }
        for (i, v) in sys.vertices.iter().enumerate() {
            if v.fixed {
                grad[i] = DVec2::ZERO
            }
        }
        // A few preconditioned Poisson steps accelerate long-wavelength
        // errors. Use diagonal steps for the nonlinear tail penalty.
        if it.is_multiple_of(12) && barrier == 0. {
            solver::metric_step(
                &mut grad,
                &diag,
                |p, y| {
                    for i in 0..n {
                        y[i] = p[i] * (diag[i] * 0.25 + sys.vertices[i].spring)
                    }
                    for e in &sys.elements {
                        solver::add_laplacian(e.ids, e.g, e.face.area, p, y);
                    }
                    for (i, v) in sys.vertices.iter().enumerate() {
                        if v.fixed {
                            y[i] = DVec2::ZERO
                        }
                    }
                },
                token,
            );
        } else {
            for i in 0..n {
                grad[i] /= diag[i].max(1e-12)
            }
        }
        let mut accepted = false;
        for _ in 0..16 {
            if opts.deadline.is_some_and(|v| Instant::now() >= v) {
                break;
            }
            for i in 0..n {
                trial[i] = x[i] - grad[i] * step
            }
            if sys.energy(&trial, barrier, target, area_cap, None) < prev {
                std::mem::swap(&mut x, &mut trial);
                step = (step * 1.1).min(0.67);
                accepted = true;
                break;
            }
            step *= 0.5;
        }
        out.iterations = it + 1;
        if !accepted || step < 1e-9 {
            break;
        }
    }
    if !sys.project(&mut x, opts.preserve_direction) {
        out.reason = "direction_guard";
        return Ok(out);
    }
    let mut uv = sys.export(&x, input, opts);
    if sys
        .score(&uv, opts.limits)
        .is_some_and(|c| c.area_distortion > before.area_distortion)
    {
        let cap = before.area_distortion.powf(0.98);
        for _ in 0..32 {
            check_cancel(token)?;
            if opts.deadline.is_some_and(|v| Instant::now() >= v) {
                break;
            }
            sys.constrain_areas(&mut x, cap);
            out.projection_steps += 1;
            if !sys.project(&mut x, opts.preserve_direction) {
                break;
            }
            uv = sys.export(&x, input, opts);
            if sys
                .score(&uv, opts.limits)
                .is_some_and(|c| c.improves(before, opts))
            {
                break;
            }
        }
    }
    let Some(candidate) = sys.score(&uv, opts.limits) else {
        out.reason = "flip_guard";
        return Ok(out);
    };
    if !candidate.improves(before, opts) {
        out.reason = if candidate.max > before.max {
            "axis_guard"
        } else if candidate.linear > before.linear {
            "linear_guard"
        } else if candidate.area_distortion > before.area_distortion {
            "area_guard"
        } else if (candidate.area / before.area - 1.).abs() > opts.area_tolerance {
            "density_guard"
        } else {
            "no_improvement"
        };
        return Ok(out);
    }
    // Recheck direction after Float32 conversion in the same unique-vertex
    // frame used by the projector, including all fixed vertices.
    for (e, t) in sys.elements.iter().zip(&uv) {
        for (i, &p) in e.ids.into_iter().zip(t) {
            x[i] = (p - sys.origin) / sys.density
        }
    }
    let mut rotation = DVec2::ZERO;
    for (&p, &q) in sys.original.iter().zip(&x) {
        rotation += DVec2::new(p.dot(q), p.perp_dot(q))
    }
    let angle = rotation.y.atan2(rotation.x).to_degrees();
    if !angle.is_finite() || (opts.preserve_direction && angle.abs() > 0.001) {
        out.reason = "direction_guard";
        return Ok(out);
    }
    let tris: Vec<_> = uv
        .iter()
        .map(|&points| UvTriangle {
            points,
            chart_id: 0,
        })
        .collect();
    let valid = validation::validate(
        &tris,
        &ValidationOptions {
            check_bounds: false,
            budget: 90_000_000,
            ..Default::default()
        },
        None,
        token,
    )?;
    if valid.is_valid() {
        out.direction_delta_deg = angle;
        out.points = Some(uv);
        out.reason = "improved"
    } else {
        out.reason = "overlap_guard"
    }
    Ok(out)
}
