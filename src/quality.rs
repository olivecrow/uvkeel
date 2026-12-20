//! Chart-local quality in a Euclidean UV space. No atlas bounds or inter-chart tests.
use crate::{
    MAX_TRIANGLES, check_cancel,
    error::{Result, UvError},
    unwrapping::topology::Face,
    validation::{self, UvTriangle, ValidationOptions},
};
use glam::{DVec2, DVec3};
use std::{collections::BTreeMap, sync::atomic::AtomicBool};

/// Principal stretches relative to the RMS density of this chart.
#[derive(Debug, Clone, Copy)]
pub struct Distortion {
    pub axis_ratio: f64,
    pub stretch: f64,
    pub compression: f64,
    pub area_scale: f64,
}
impl Distortion {
    pub fn linear(self) -> f64 {
        self.stretch.max(self.compression)
    }
    pub fn area(self) -> f64 {
        self.area_scale.max(self.area_scale.recip())
    }
    pub fn exceeds(self, limits: Limits) -> bool {
        self.axis_ratio > limits.axis || self.linear() > limits.linear || self.area() > limits.area
    }
}
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub axis: f64,
    pub linear: f64,
    pub area: f64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            axis: 1.5,
            linear: f64::INFINITY,
            area: f64::INFINITY,
        }
    }
}

#[derive(Default, Debug, Clone)]
pub struct Sample {
    pub uv_area: f64,
    pub surface_m2: Option<f64>,
    pub flipped: bool,
    pub collapsed: bool,
    pub overlapping: bool,
    pub distortion: Option<Distortion>,
}
#[derive(Default, Debug)]
pub struct Quality {
    pub samples: Vec<Sample>,
    pub charts: BTreeMap<i32, Vec<usize>>,
    pub overlaps: usize,
    pub pairs: Vec<[usize; 2]>,
    pub incomplete: bool,
}

/// The singular values come from the two complex components of the
/// differential. Compute the smaller value from the determinant to avoid
/// subtracting nearly equal lengths on thin triangles.
pub(crate) fn differential(face: &Face, [a, b, c]: [DVec2; 3], density: f64) -> Distortion {
    let x = (b - a) * face.inv_len;
    let y = (c - a - x * face.local.x) / face.local.y;
    let det = (b - a).perp_dot(c - a).abs() / (2. * face.area);
    let major = ((x - y.perp()).length() + (x + y.perp()).length()) * 0.5;
    let minor = det / major;
    Distortion {
        axis_ratio: (major / minor).max(1.),
        stretch: major / density,
        compression: density / minor,
        area_scale: det / (density * density),
    }
}

/// Supply one position triple per UV triangle, in exactly the same order.
/// With None only UV geometry is measured. An incomplete audit has no verdict.
pub fn measure(
    triangles: &[UvTriangle],
    surface: Option<&[[DVec3; 3]]>,
    budget: usize,
    token: &AtomicBool,
) -> Result<Quality> {
    check_cancel(token)?;
    let n = triangles.len();
    if !(1..=MAX_TRIANGLES).contains(&n) || budget == 0 || surface.is_some_and(|s| s.len() != n) {
        return Err(UvError::InvalidInput);
    }
    let mut out = Quality {
        samples: vec![Sample::default(); n],
        ..Default::default()
    };
    for (i, t) in triangles.iter().enumerate() {
        if t.chart_id < 0 {
            return Err(UvError::InvalidInput);
        }
        out.charts.entry(t.chart_id).or_default().push(i);
    }
    let mut remaining = budget;
    for ids in out.charts.values() {
        check_cancel(token)?;
        if remaining == 0 && ids.len() > 1 {
            out.incomplete = true;
            break;
        }
        // Separate BVHs keep coincident local charts from exhausting the broad phase.
        let tris: Vec<_> = ids.iter().map(|&i| triangles[i]).collect();
        let mut flags = vec![0; ids.len()];
        let report = validation::validate(
            &tris,
            &ValidationOptions {
                check_bounds: false,
                self_only: true,
                budget: remaining.max(1),
                max_examples: 8,
                ..Default::default()
            },
            Some(&mut flags),
            token,
        )?;
        if report.incomplete {
            out.incomplete = true;
            break;
        }
        remaining -= report.exact_tests;
        out.overlaps += report.overlaps;
        out.pairs.extend(
            report
                .examples
                .iter()
                .map(|p| [ids[p.triangle_a], ids[p.triangle_b]]),
        );
        let mut area = 0.;
        for (&i, flag) in ids.iter().zip(flags) {
            let t = triangles[i].points;
            let det = (t[1] - t[0]).perp_dot(t[2] - t[0]);
            let sample = &mut out.samples[i];
            sample.collapsed = validation::collapsed(t, det.abs());
            sample.flipped = !sample.collapsed && det < 0.;
            sample.overlapping = !sample.collapsed && flag != 0;
            sample.uv_area = det.abs() * 0.5;
            if let Some(mesh) = surface {
                let f = Face::new(mesh[i])?;
                sample.surface_m2 = Some(f.area);
                area += f.area;
            }
        }
        if let Some(mesh) = surface {
            let density = (report.total_area / area).sqrt();
            for &i in ids {
                let s = &mut out.samples[i];
                if !s.collapsed {
                    let d = differential(&Face::new(mesh[i])?, triangles[i].points, density);
                    if ![d.axis_ratio, d.stretch, d.compression, d.area()]
                        .iter()
                        .all(|v| v.is_finite())
                    {
                        return Err(UvError::InvalidInput);
                    }
                    s.distortion = Some(d);
                }
            }
        }
    }
    Ok(out)
}

/// Quantiles use a triangle's physical area as its weight.
pub struct Distribution {
    pub max: f64,
    pub median: f64,
    pub p90: f64,
    pub p95: f64,
    pub p99: f64,
    pub worst: usize,
    pub over_m2: f64,
    pub over_percent: f64,
}
impl Quality {
    pub fn distribution(
        &self,
        ids: &[usize],
        value: fn(Distortion) -> f64,
        threshold: f64,
    ) -> Option<Distribution> {
        let mut total = 0.;
        let mut over = 0.;
        let mut values = Vec::with_capacity(ids.len());
        for &i in ids {
            let s = self.samples.get(i)?;
            let area = s.surface_m2?;
            total += area;
            if let Some(d) = s.distortion {
                let v = value(d);
                if v > threshold {
                    over += area
                }
                values.push((v, area, i));
            }
        }
        values.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)));
        let &(max, _, worst) = values.last()?;
        let weight = values.iter().map(|v| v.1).sum::<f64>();
        let mut accumulated = 0.;
        let mut quantiles = [max; 4];
        let mut next = 0;
        for (v, w, _) in values {
            accumulated += w;
            while next < 4 && accumulated >= weight * [0.5, 0.9, 0.95, 0.99][next] {
                quantiles[next] = v;
                next += 1;
            }
            if next == 4 {
                break;
            }
        }
        let [median, p90, p95, p99] = quantiles;
        Some(Distribution {
            max,
            median,
            p90,
            p95,
            p99,
            worst,
            over_m2: over,
            over_percent: 100. * over / total,
        })
    }
}
