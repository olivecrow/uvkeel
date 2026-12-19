//! Analytic projections. Longitude is lifted in turns before conversion to pixels.
use super::{MapMode, MapOptions, MapResult, Result, Topology};
use crate::{check_cancel, error::UvError};
use glam::{DVec2, DVec3};
use rayon::{ThreadPool, prelude::*};
use std::f64::consts::TAU;
use std::sync::atomic::AtomicBool;

fn frame(u: DVec3, v: DVec3) -> Result<[DVec3; 3]> {
    let u = u.try_normalize().ok_or(UvError::InvalidInput)?;
    let w = u.cross(v).try_normalize().ok_or(UvError::InvalidInput)?;
    Ok([u, w.cross(u), w])
}
fn face_axes(n: DVec3) -> [DVec3; 2] {
    let up = if n.y.abs() > 0.9999 {
        DVec3::Z
    } else {
        DVec3::Y
    };
    let u = up.cross(n).normalize();
    [u, n.cross(u)]
}
fn frame_key(axes: [DVec3; 2]) -> [DVec3; 2] {
    axes.map(|axis| (axis * 1e4).round())
}
fn project_point(p: DVec3, u: DVec3, v: DVec3, c: &MapOptions) -> DVec2 {
    let d = p - c.tile_origin;
    DVec2::new(d.dot(u), d.dot(v)) * c.pixels_per_metre
}
// First propagate unambiguous directions across near-45 degree regions.
// A component made entirely of ties starts from its first face.
fn box_sides(t: &Topology, axes: [DVec3; 3], token: &AtomicBool) -> Result<Vec<u8>> {
    let mut side = vec![u8::MAX; t.mesh.faces.len()];
    let mut masks = vec![0u8; t.mesh.faces.len()];
    let mut queue = Vec::new();
    for (i, f) in t.mesh.faces.iter().enumerate() {
        if !t.mesh.selected[i] {
            continue;
        }
        let d = axes.map(|a| a.dot(f.normal));
        let best = d.into_iter().map(f64::abs).fold(0., f64::max);
        for (k, dot) in d.into_iter().enumerate() {
            if dot.abs() >= best - 0.035 {
                masks[i] |= 1 << (2 * k + usize::from(dot < 0.));
            }
        }
        if masks[i].is_power_of_two() {
            side[i] = masks[i].trailing_zeros() as u8;
            queue.push(i)
        }
    }
    let mut cursor = 0;
    for seed in 0..=side.len() {
        while cursor < queue.len() {
            if cursor % 4096 == 0 {
                check_cancel(token)?;
            }
            let i = queue[cursor];
            cursor += 1;
            for j in 0..3 {
                if let Some((n, _)) = t.mesh.faces[i].neighbor(j)
                    && side[n] == u8::MAX
                    && masks[n] & (1 << side[i]) != 0
                {
                    side[n] = side[i];
                    queue.push(n)
                }
            }
        }
        if seed < side.len() && t.mesh.selected[seed] && side[seed] == u8::MAX {
            side[seed] = masks[seed].trailing_zeros() as u8;
            queue.push(seed)
        }
    }
    Ok(side)
}
fn box_axes([x, y, z]: [DVec3; 3], side: u8) -> (DVec3, DVec3) {
    match side {
        0 => (-z, y),
        1 => (z, y),
        2 => (x, -z),
        3 => (x, z),
        4 => (x, y),
        _ => (-x, y),
    }
}
fn parallel<T: Send>(
    work: &mut [T],
    pool: Option<&ThreadPool>,
    f: impl Fn(usize, &mut T) + Sync + Send,
) {
    if work.len() >= 4096
        && let Some(pool) = pool
    {
        pool.install(|| work.par_iter_mut().enumerate().for_each(|(i, x)| f(i, x)))
    } else {
        for (i, x) in work.iter_mut().enumerate() {
            f(i, x)
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Projection {
    side: u8,
    uvs: [DVec2; 3],
    // Per-corner integer lifts are kept separate to give both sides of a
    // shared edge bit-identical coordinates after propagation.
    lift: [i32; 3],
    periodic: bool,
}
impl Projection {
    fn longitude(&self, j: usize) -> f64 {
        self.uvs[j].x + self.lift[j] as f64
    }
    fn center(&self) -> f64 {
        (0..3).map(|j| self.longitude(j)).sum::<f64>() / 3.
    }
    fn lift_angles(&mut self, pole: Option<usize>) {
        let mut order = [0, 1, 2];
        order.sort_unstable_by(|&a, &b| self.uvs[a].x.total_cmp(&self.uvs[b].x));
        // Remove the largest circular gap, including the wrap gap.
        let mut gap = 1. + self.uvs[order[0]].x - self.uvs[order[2]].x;
        let mut split = 0;
        for j in 1..3 {
            let g = self.uvs[order[j]].x - self.uvs[order[j - 1]].x;
            if g > gap {
                gap = g;
                split = j
            }
        }
        for &j in &order[..split] {
            self.lift[j] = 1
        }
        if let Some(k) = pole {
            self.uvs[k].x = 0.5 * (self.longitude((k + 1) % 3) + self.longitude((k + 2) % 3));
            self.lift[k] = 0;
        }
    }
}
fn polar(
    t: &Topology,
    c: &MapOptions,
    pool: Option<&ThreadPool>,
    faces: &mut [Projection],
    token: &AtomicBool,
) -> Result<f64> {
    let [axis, seam, tangent] = frame(c.axis, c.seam_direction)?;
    let sphere = c.mapping == MapMode::Spherical;
    let mut sum = 0.;
    let mut count = 0;
    if c.radius <= 0. {
        // A high-valence vertex should not bias the inferred radius.
        let mut seen = vec![false; t.geom.iter().copied().max().unwrap_or(0) as usize + 1];
        for (i, f) in t.mesh.faces.iter().enumerate() {
            if i % 4096 == 0 {
                check_cancel(token)?
            }
            if !t.mesh.selected[i] {
                continue;
            }
            if !sphere && axis.dot(f.normal).abs() > 0.999 {
                continue;
            }
            for (j, p) in f.p.into_iter().enumerate() {
                let id = t.geom[3 * i + j] as usize;
                if std::mem::replace(&mut seen[id], true) {
                    continue;
                }
                let q = p - c.tile_origin;
                sum += if sphere {
                    q.length()
                } else {
                    q.cross(axis).length()
                };
                count += 1;
            }
        }
    }
    let r = if c.radius > 0. {
        c.radius
    } else if count > 0 {
        sum / count as f64
    } else {
        1.
    };
    if !r.is_finite() || r <= 0. {
        return Err(UvError::InvalidInput);
    }
    let ppm = c.pixels_per_metre;
    parallel(faces, pool, |i, face| {
        if !t.mesh.selected[i] || token.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let f = &t.mesh.faces[i];
        let p = f.p.map(|p| p - c.tile_origin);
        let dot = axis.dot(f.normal);
        if !sphere && dot.abs() > 0.999 {
            face.side = 1 + u8::from(dot < 0.);
            face.uvs = p.map(|q| DVec2::new(q.dot(seam), q.dot(tangent) * dot.signum()) * ppm);
            return;
        }
        face.periodic = true;
        let mut pole = None;
        for (j, q) in p.into_iter().enumerate() {
            let (x, y, h) = (q.dot(seam), q.dot(tangent), q.dot(axis));
            let rad = x.hypot(y);
            if rad <= 1e-12 * q.length() {
                pole = Some(j)
            }
            let angle = (y.atan2(x) / TAU).rem_euclid(1.);
            let height = if sphere { r * h.atan2(rad) } else { h };
            face.uvs[j] = DVec2::new(if angle == 1. { 0. } else { angle }, height * ppm);
        }
        if let Some(k) = pole {
            face.uvs[k].x = face.uvs[(k + 1) % 3].x
        }
        face.lift_angles(pole);
    });
    Ok(if c.circumference_repeats > 0. {
        c.circumference_repeats * c.width_px as f64
    } else {
        r * TAU * ppm
    })
}

pub(super) fn project(
    t: &Topology,
    c: &MapOptions,
    pool: Option<&ThreadPool>,
    token: &AtomicBool,
) -> Result<MapResult> {
    let mut faces = vec![Projection::default(); t.mesh.faces.len()];
    let mut period = 1.;
    if matches!(c.mapping, MapMode::Spherical | MapMode::Cylindrical) {
        period = polar(t, c, pool, &mut faces, token)?;
    } else if c.mapping != MapMode::Faces {
        let axes = if matches!(c.mapping, MapMode::Plane | MapMode::Box) {
            frame(c.u_axis, c.v_axis)?
        } else {
            [DVec3::X, DVec3::Y, DVec3::Z]
        };
        let sides: Vec<_> = if c.mapping == MapMode::Box {
            box_sides(t, axes, token)?
        } else {
            vec![]
        };
        parallel(&mut faces, pool, |i, face| {
            if !t.mesh.selected[i] || token.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
            let f = &t.mesh.faces[i];
            let (u, v) = match c.mapping {
                MapMode::Edit => {
                    face.uvs = std::array::from_fn(|j| t.mesh.input_uv[3 * i + j] * c.size());
                    return;
                }
                MapMode::Box => {
                    face.side = sides[i];
                    box_axes(axes, face.side)
                }
                _ => (axes[0], axes[1]),
            };
            face.uvs = f.p.map(|p| project_point(p, u, v, c));
        });
    }
    let mut out = MapResult::empty(faces.len());
    let mut shift = vec![0; faces.len()];
    let mut queue = vec![];
    let mut id = 0;
    for seed in 0..faces.len() {
        if seed % 4096 == 0 {
            check_cancel(token)?;
        }
        if !t.mesh.selected[seed] || out.chart_ids[seed] >= 0 {
            continue;
        }
        queue.clear();
        queue.push(seed);
        // Use one exact basis throughout a coplanar component so shared
        // corners agree bit for bit even when normals differ slightly.
        let upright = (c.mapping == MapMode::Faces).then(|| {
            let axes = face_axes(t.mesh.faces[seed].normal);
            (axes, frame_key(axes))
        });
        shift[seed] = if faces[seed].periodic {
            -(faces[seed].center().floor() as i32)
        } else {
            0
        };
        out.chart_ids[seed] = id;
        let mut cursor = 0;
        while cursor < queue.len() {
            if cursor % 4096 == 0 {
                check_cancel(token)?;
            }
            let i = queue[cursor];
            cursor += 1;
            let f = &faces[i];
            for j in 0..3 {
                let mut p = if let Some(([u, v], _)) = upright {
                    project_point(t.mesh.faces[i].p[j], u, v, c)
                } else {
                    f.uvs[j]
                };
                if f.periodic {
                    p.x = (p.x + (f.lift[j] + shift[i]) as f64) * period
                }
                out.uvs[3 * i + j] = p;
                let Some((n, k)) = t.mesh.faces[i].neighbor(j) else {
                    continue;
                };
                let other = &faces[n];
                if out.chart_ids[n] >= 0 || other.side != f.side {
                    continue;
                }
                if let Some((_, key)) = upright {
                    let normal = t.mesh.faces[n].normal;
                    if t.mesh.faces[i].normal.dot(normal) < 1. - 1e-8
                        || frame_key(face_axes(normal)) != key
                    {
                        continue;
                    }
                }
                if f.periodic {
                    let a = f.longitude(j) - other.longitude((k + 1) % 3);
                    let b = f.longitude((j + 1) % 3) - other.longitude(k);
                    let delta = a.round();
                    if (a - delta).abs() > 1e-10 || (b - delta).abs() > 1e-10 {
                        continue;
                    }
                    let offset = shift[i] + delta as i32;
                    // The branch cut follows the requested meridian, never the BFS frontier.
                    if !(0.0..1.).contains(&(other.center() + offset as f64)) {
                        continue;
                    }
                    shift[n] = offset;
                }
                out.chart_ids[n] = id;
                queue.push(n);
            }
        }
        id += 1;
    }
    Ok(out)
}
