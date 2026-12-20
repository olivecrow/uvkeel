//! Matrix-free least squares and local-rotation Poisson refinement.
use super::{
    Scratch, SolverProfile,
    topology::{Face, Patch, stretch},
};
use crate::validation::{UvTriangle, ValidationOptions, validate};
use glam::DVec2;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub(super) struct PcgBuffers {
    residual: Vec<DVec2>,
    direction: Vec<DVec2>,
    product: Vec<DVec2>,
}
impl Scratch {
    fn prepare(&mut self, n: usize) {
        self.pcg.residual.resize(n, DVec2::ZERO);
        self.pcg.direction.resize(n, DVec2::ZERO);
        self.pcg.product.resize(n, DVec2::ZERO);
        self.diag.resize(n, 0.);
        self.diag.fill(0.);
        self.rows.clear();
    }
}

// Jacobi-preconditioned conjugate gradients. Callers supply the initial
// residual (including constraints) and the action of the normal operator.
// V1 uses exact division to preserve stopping iterations. Reuse the diagonal
// storage for inverse weights only when every reciprocal is representable.
fn invert_diagonal(diag: &mut [f64], reciprocal: bool) -> bool {
    if !reciprocal
        || !diag
            .iter()
            .all(|&x| x >= f64::MIN_POSITIVE && x.is_finite())
    {
        return false;
    }
    for value in diag {
        *value = value.recip();
    }
    true
}

fn solve_pcg<const INVERSE: bool, F: Fn(&[DVec2], &mut [DVec2])>(
    solution: &mut [DVec2],
    diagonal: &[f64],
    buffers: &mut PcgBuffers,
    iterations: usize,
    relative_tolerance: f64,
    apply: F,
    token: &AtomicBool,
) {
    let PcgBuffers {
        residual,
        direction,
        product,
    } = buffers;
    let n = solution.len();
    let (residual, direction, product, diagonal) = (
        &mut residual[..n],
        &mut direction[..n],
        &mut product[..n],
        &diagonal[..n],
    );
    let weight = |v: DVec2, d: f64| if INVERSE { v * d } else { v / d };
    for ((d, &r), &w) in direction.iter_mut().zip(residual.iter()).zip(diagonal) {
        *d = weight(r, w)
    }
    let dot = |a: &[DVec2], b: &[DVec2]| a.iter().zip(b).map(|(&u, &v)| u.dot(v)).sum::<f64>();
    let mut delta = dot(residual, direction);
    let tolerance = delta * relative_tolerance;
    for _ in 0..iterations {
        if delta <= tolerance || token.load(Ordering::Relaxed) {
            break;
        }
        apply(direction, product);
        let denominator = dot(direction, product);
        if denominator <= 0. {
            break;
        }
        let alpha = delta / denominator;
        let mut next = 0.;
        for i in 0..solution.len() {
            solution[i] += direction[i] * alpha;
            residual[i] -= product[i] * alpha;
            let rr = residual[i].length_squared();
            next += if INVERSE {
                rr * diagonal[i]
            } else {
                rr / diagonal[i]
            };
        }
        let beta = next / delta;
        for i in 0..solution.len() {
            direction[i] = weight(residual[i], diagonal[i]) + direction[i] * beta
        }
        delta = next;
    }
}

// A complex multiply uses two packed doubles. Keeping the order of all
// additions is important for the legacy conjugate-gradient stopping tests.
#[cfg(target_arch = "x86_64")]
#[inline]
fn normal_row(t: [usize; 3], c: [DVec2; 3], x: &[DVec2], y: &mut [DVec2]) {
    use std::arch::x86_64::*;
    // SAFETY: SSE2 is baseline on x86-64. Each load/store uses exactly
    // the two contiguous f64s in a bounds-checked repr(C) DVec2.
    unsafe {
        let load = |v: &DVec2| _mm_loadu_pd(std::ptr::from_ref(v).cast());
        let swap = |a| _mm_shuffle_pd::<1>(a, a);
        let mul = |a, b| _mm_mul_pd(a, b);
        let add = |a, b| _mm_add_pd(a, b);
        // The local base edge lies on +X, hence c2 is real and
        // Im(c0) = -Im(c1). Share one shuffled product in the adjoint.
        let real = [c[0].x, c[1].x, c[2].x].map(|v| _mm_set1_pd(v));
        let imag = _mm_set_pd(c[1].y, -c[1].y);
        let [a, b, d] = t.map(|i| load(&x[i]));
        let z = add(
            add(
                _mm_sub_pd(mul(real[0], a), mul(imag, swap(a))),
                add(mul(real[1], b), mul(imag, swap(b))),
            ),
            mul(real[2], d),
        );
        let w = mul(imag, swap(z));
        let values = [
            add(mul(real[0], z), w),
            _mm_sub_pd(mul(real[1], z), w),
            mul(real[2], z),
        ];
        for j in 0..3 {
            let dst = &mut y[t[j]];
            _mm_storeu_pd(std::ptr::from_mut(dst).cast(), add(load(dst), values[j]));
        }
    }
}
#[cfg(not(target_arch = "x86_64"))]
use scalar_normal_row as normal_row;

#[cfg(any(test, not(target_arch = "x86_64")))]
fn scalar_normal_row(t: [usize; 3], c: [DVec2; 3], x: &[DVec2], y: &mut [DVec2]) {
    let d = c[0].rotate(x[t[0]]) + c[1].rotate(x[t[1]]) + c[2].rotate(x[t[2]]);
    for j in 0..3 {
        y[t[j]] += DVec2::new(c[j].x, -c[j].y).rotate(d)
    }
}

// Matrix-free LSCM normal equations. Each complex row encodes a triangle's
// Cauchy-Riemann residual, weighted by the square root of its 3D area.
pub(super) fn solve_lscm(
    patch: &mut Patch,
    faces: &[Face],
    work: &mut Scratch,
    token: &AtomicBool,
) {
    let n = patch.uv.len();
    if n < 4
        || patch
            .ids
            .iter()
            .zip(&patch.indices)
            .all(|(&i, indices)| stretch(&faces[i], indices.map(|k| patch.uv[k])) < 1.000001)
    {
        return;
    }
    let far = |v: DVec2| {
        patch
            .uv
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.distance_squared(v).total_cmp(&b.1.distance_squared(v)))
            .unwrap()
            .0
    };
    let a = far(DVec2::ZERO);
    let b = far(patch.uv[a]);
    work.prepare(n);
    let Scratch {
        diag, rows, pcg, ..
    } = work;
    rows.reserve(patch.ids.len());
    for (&i, &indices) in patch.ids.iter().zip(&patch.indices) {
        let face = &faces[i];
        let u = DVec2::X * face.len;
        let v = face.local;
        let coefficients = [u - v, v, -u].map(|x| x / face.area.sqrt());
        for j in 0..3 {
            diag[indices[j]] += coefficients[j].length_squared()
        }
        rows.push((indices, coefficients, 1.));
    }

    let apply = |x: &[DVec2], y: &mut [DVec2]| {
        let y = &mut y[..x.len()];
        y.fill(DVec2::ZERO);
        for &(indices, coefficients, _) in rows.iter() {
            normal_row(indices, coefficients, x, y);
        }
        y[a] = DVec2::ZERO;
        y[b] = DVec2::ZERO;
    };
    apply(&patch.uv, &mut pcg.residual);
    for v in &mut pcg.residual {
        *v = -*v
    }
    let solve = if invert_diagonal(diag, work.profile == SolverProfile::Indexed) {
        solve_pcg::<true, _>
    } else {
        solve_pcg::<false, _>
    };
    solve(
        &mut patch.uv,
        diag,
        pcg,
        (2 * n).min(120),
        1e-14,
        apply,
        token,
    );
}

pub(super) fn acceptable(
    patch: &Patch,
    faces: &[Face],
    seams: bool,
    work: &mut Scratch,
    token: &AtomicBool,
) -> bool {
    // The indexed path can try more joins, so keep a tighter per-face
    // bound as well as the same area-weighted stretch and density checks.
    let max_stretch = match (seams, work.profile) {
        (true, _) => 3.5,
        (false, SolverProfile::Legacy) => 1.47,
        (false, SolverProfile::Indexed) => 1.40,
    };
    let triangles = &mut work.tris;
    triangles.clear();
    triangles.reserve(patch.ids.len());
    let mut uv_area = 0.;
    let mut density_sum = 0.;
    let mut weighted_stretch = 0.;
    let mut area = 0.;
    for (&i, indices) in patch.ids.iter().zip(&patch.indices) {
        let p = indices.map(|v| patch.uv[v].as_vec2().as_dvec2());
        let face = &faces[i];
        let distortion = stretch(face, p);
        if !distortion.is_finite() || distortion > max_stretch {
            return false;
        }
        weighted_stretch += distortion * face.area;
        let uv = (p[1] - p[0]).perp_dot(p[2] - p[0]) * 0.5;
        uv_area += uv;
        density_sum += (uv * face.area).sqrt();
        area += face.area;
        triangles.push(UvTriangle {
            points: p,
            chart_id: 0,
        })
    }
    // Area-weighted linear texel density after the packer's per-chart
    // normalization. LSCM alone permits large changes in this scale.
    let cv2 = (area * uv_area / (density_sum * density_sum) - 1.).max(0.);
    let limit = if seams { 1.045 } else { 1.023 };
    let penalty = if seams { 0. } else { 3.0 };
    weighted_stretch + penalty * cv2 * area <= area * limit
        && validate(
            triangles,
            &ValidationOptions {
                check_bounds: false,
                max_examples: 0,
                ..Default::default()
            },
            None,
            token,
        )
        .is_ok_and(|audit| audit.is_valid())
}

pub(super) fn metric_gradients(face: &Face) -> [DVec2; 3] {
    let q = face.local;
    let u = DVec2::new(face.inv_len, -q.x / (face.len * q.y));
    let v = DVec2::new(0., 1. / q.y);
    [-u - v, u, v]
}

pub(super) fn metric_step(
    gradient: &mut [DVec2],
    diag: &[f64],
    apply: impl Fn(&[DVec2], &mut [DVec2]),
    token: &AtomicBool,
) {
    let n = gradient.len();
    let mut buffers = PcgBuffers {
        residual: gradient.to_vec(),
        direction: vec![DVec2::ZERO; n],
        product: vec![DVec2::ZERO; n],
    };
    gradient.fill(DVec2::ZERO);
    solve_pcg::<false, _>(gradient, diag, &mut buffers, 8, 1e-9, apply, token)
}

pub(super) fn add_laplacian(
    indices: [usize; 3],
    g: [DVec2; 3],
    w: f64,
    x: &[DVec2],
    y: &mut [DVec2],
) {
    apply_row(indices, g, w, x, y, false)
}
fn apply_row(indices: [usize; 3], g: [DVec2; 3], w: f64, x: &[DVec2], y: &mut [DVec2], rhs: bool) {
    let mut u = DVec2::ZERO;
    let mut v = DVec2::ZERO;
    for k in 0..3 {
        u += x[indices[k]] * g[k].x;
        v += x[indices[k]] * g[k].y
    }
    if rhs {
        let r = (u - v.perp()).normalize_or_zero();
        u = r - u;
        v = r.perp() - v
    }
    for k in 0..3 {
        y[indices[k]] += (u * g[k].x + v * g[k].y) * w
    }
}

// Minimize metric error after the conformal solve. Fit one proper rotation per
// face and solve two Poisson equations together, fixing just the translation.
// Keep the earlier parameterization if the new one introduces any invalid face.
pub(super) fn refine_metric(
    patch: &mut Patch,
    faces: &[Face],
    seams: bool,
    work: &mut Scratch,
    token: &AtomicBool,
) {
    if patch.ids.len() < 2 {
        return;
    }
    let mut measure = 0.;
    let mut area = 0.;
    let mut error = 0.;
    for (&i, indices) in patch.ids.iter().zip(&patch.indices) {
        let [a, b, c] = indices.map(|k| patch.uv[k]);
        let face = &faces[i];
        area += face.area;
        measure += (b - a).perp_dot(c - a) * 0.5;
        error += face.area * (stretch(face, [a, b, c]) - 1.);
    }
    if error < 1e-6 * area || measure <= 0. {
        return;
    }
    let origin = patch.uv[0];
    let scale = (area / measure).sqrt();
    work.prepare(patch.uv.len());
    let Scratch {
        x, diag, rows, pcg, ..
    } = work;
    x.clear();
    x.extend(patch.uv.iter().map(|&v| (v - origin) * scale));
    rows.reserve(patch.ids.len());
    for (&i, &indices) in patch.ids.iter().zip(&patch.indices) {
        let face = &faces[i];
        let gradients = metric_gradients(face);
        for j in 0..3 {
            diag[indices[j]] += face.area * gradients[j].length_squared()
        }
        rows.push((indices, gradients, face.area));
    }

    let apply = |x: &[DVec2], y: &mut [DVec2], rhs: bool| {
        y.fill(DVec2::ZERO);
        for &(indices, g, w) in rows.iter() {
            apply_row(indices, g, w, x, y, rhs);
        }
        y[0] = DVec2::ZERO;
    };

    let solve = if invert_diagonal(diag, work.profile == SolverProfile::Indexed) {
        solve_pcg::<true, _>
    } else {
        solve_pcg::<false, _>
    };
    for _ in 0..3 {
        apply(x, &mut pcg.residual, true);
        let iterations = x.len().min(32);
        solve(
            x,
            diag,
            pcg,
            iterations,
            1e-9,
            |v: &[DVec2], out: &mut [DVec2]| apply(v, out, false),
            token,
        );
    }
    std::mem::swap(&mut patch.uv, x);
    if !acceptable(patch, faces, seams, work, token) {
        std::mem::swap(&mut patch.uv, &mut work.x)
    }
}

#[cfg(all(test, target_arch = "x86_64"))]
#[test]
fn sse2_matches_scalar_normal_equations() {
    let x = [
        DVec2::new(-0.45, 2.8),
        DVec2::new(1.2, -3.8),
        DVec2::new(0.1, 0.9),
    ];
    let mut scalar = x;
    let mut packed = x;
    for indices in [[0, 1, 2], [2, 1, 0], [1, 2, 0]] {
        for q in [DVec2::new(0.3, 2.5), DVec2::new(-1.45, 1e-5), DVec2::Y] {
            let base = DVec2::X * 2.45;
            let coeff = [base - q, q, -base].map(|v| v / (q.y * base.x * 0.5).sqrt());
            scalar_normal_row(indices, coeff, &x, &mut scalar);
            normal_row(indices, coeff, &x, &mut packed);
            assert_eq!(packed, scalar);
        }
    }
}

#[test]
fn reciprocal_preconditioner_is_all_or_nothing() {
    let mut weights = [2., 4., 0.5];
    assert!(!invert_diagonal(&mut weights, false));
    assert_eq!(weights, [2., 4., 0.5]);
    assert!(invert_diagonal(&mut weights, true));
    assert_eq!(weights, [0.5, 0.25, 2.]);
    let mut extreme = [2., f64::from_bits(1)];
    assert!(!invert_diagonal(&mut extreme, true));
    assert_eq!(extreme[0], 2.);
}
