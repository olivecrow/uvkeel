use glam::DVec2;
use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
    sync::atomic::AtomicBool,
};
use uv_tools::{
    mapping::{MapOptions, MeshInput, map},
    packing::{PackOptions, pack},
    types::{TriangleCorner, UnwrapMode, UvChart},
    unwrapping::{UnwrapOptions, UnwrapResult, unwrap},
    validation::{UvTriangle, ValidationOptions, validate},
};
fn read<const N: usize>(f: &mut impl Read) -> std::io::Result<[u8; N]> {
    let mut b = [0; N];
    f.read_exact(&mut b)?;
    Ok(b)
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut a = std::env::args().skip(1).peekable();
    let indexed = a.next_if(|arg| arg == "--map").is_some();
    let path = a
        .next()
        .ok_or("uv_bench file.uv [seconds] [workers] [repetitions] [output.xy] or uv_bench [--map] file.mesh [angle] [auto|seams|planar|manual] [repetitions]")?;
    let mut f = BufReader::new(File::open(&path)?);
    if path.ends_with(".mesh") {
        let mut src = Vec::new();

        let mut buf = [0u8; 20];
        if f.get_ref().metadata()?.len() > 30_000_000 {
            return Err("more than 500000 triangles".into());
        }
        while f.read(&mut buf[..1])? == 1 {
            f.read_exact(&mut buf[1..])?;
            let x = |i: usize| f32::from_le_bytes(buf[4 * i..4 * i + 4].try_into().unwrap()) as f64;
            src.push(TriangleCorner {
                position: glam::DVec3::new(x(0), x(1), x(2)),
                uv: DVec2::new(x(3), x(4)),
                slot: 0,
                index: 0,
            });
        }
        let angle = a.next().map(|x| x.parse()).transpose()?.unwrap_or(65.);
        let mode = match a.next().as_deref() {
            None | Some("auto") => UnwrapMode::Auto,
            Some("seams") => UnwrapMode::Seams,
            Some("planar") => UnwrapMode::Planar,
            Some("manual") => UnwrapMode::Manual,
            _ => return Err("expected auto, seams, planar or manual".into()),
        };
        let repeat = a.next().map(|v| v.parse::<u32>()).transpose()?.unwrap_or(1);
        if repeat == 0 || a.next().is_some() {
            return Err("invalid repetition count or extra argument".into());
        }
        let token = AtomicBool::new(false);
        let buffers = indexed.then(|| {
            (
                src.iter().map(|v| v.position).collect::<Vec<_>>(),
                (0..src.len() as u32).collect::<Vec<_>>(),
                src.iter().map(|v| v.uv).collect::<Vec<_>>(),
            )
        });
        let mut timings = Vec::new();
        for _ in 0..repeat {
            let start = std::time::Instant::now();
            let r = if let Some((positions, indices, uv)) = &buffers {
                let input = MeshInput {
                    positions,
                    indices,
                    input_uv: Some(uv),
                    ..Default::default()
                };
                let options = MapOptions {
                    workers: 12,
                    mode,
                    hard_angle_deg: angle,
                    pixels_per_metre: 1.,
                    width_px: 1,
                    height_px: 1,
                    ..Default::default()
                };
                let out = map(input, &options, &token)?;
                if out.self_overlaps != 0 {
                    return Err("mapping failed chart audit".into());
                }
                UnwrapResult {
                    uvs: out.uvs,
                    chart_ids: out.chart_ids,
                    chart_count: out.charts,
                    repaired_triangles: out.repaired_triangles,
                    repaired_area: out.repaired_area,
                    seam_metres: out.seam_metres,
                }
            } else {
                unwrap(
                    &src,
                    &UnwrapOptions {
                        workers: 12,
                        hard_angle_deg: angle,
                        mode,
                        ..Default::default()
                    },
                    &token,
                )?
            };
            let elapsed = start.elapsed().as_secs_f64() * 1000.;
            timings.push(elapsed);
            // Independent quality gate outside timing. Group by ID so that
            // different charts with coincident local origins are never paired.
            let mut triangles = vec![Vec::new(); r.chart_count];
            let mut verts = std::collections::HashSet::new();
            let mut totals = vec![(0., 0., 0.); r.chart_count];
            let (mut area, mut mean, mut worst, mut bad) = (0., 0., 1f64, 0.);
            for (i, t) in src.chunks_exact(3).enumerate() {
                let p = &r.uvs[i * 3..i * 3 + 3];
                triangles[r.chart_ids[i] as usize].push(UvTriangle {
                    points: p.try_into()?,
                    chart_id: r.chart_ids[i],
                });
                for j in 0..3 {
                    verts.insert((
                        t[j].position.to_array().map(f64::to_bits),
                        p[j].to_array().map(f64::to_bits),
                        r.chart_ids[i],
                    ));
                }
                let e = t[1].position - t[0].position;
                let q = t[2].position - t[0].position;
                let ar = e.cross(q).length();
                let u = (p[1] - p[0]) / e.length();
                let v = (p[2] - p[0] - u * (e.dot(q) / e.length())) * (e.length() / ar);
                if !u.perp_dot(v).is_finite() || u.perp_dot(v) <= 0. {
                    return Err(format!("invalid triangle {i}").into());
                }
                let h = (u.length_squared() + v.length_squared()) / (2. * u.perp_dot(v));
                let d = h + (h * h - 1.).max(0.).sqrt();
                let density = u.perp_dot(v).sqrt();
                let entry = &mut totals[r.chart_ids[i] as usize];
                entry.0 += ar;
                entry.1 += ar * density;
                entry.2 += ar * density * density;
                mean += ar * d;
                area += ar;
                worst = worst.max(d);
                if d > 1.5 {
                    bad += ar
                }
            }
            let audit = ValidationOptions {
                self_only: true,
                check_bounds: false,
                max_examples: 0,
                ..Default::default()
            };
            for chart in &triangles {
                if !validate(chart, &audit, None, &token)?.is_valid() {
                    return Err("invalid, overlapping or incomplete chart".into());
                }
            }
            let avg_density = totals
                .iter()
                .filter(|x| x.0 > 0.)
                .map(|&(a, b, c)| b * (a / c).sqrt())
                .sum::<f64>()
                / area;
            let cv = (avg_density.powi(-2) - 1.).max(0.).sqrt();
            println!(
                "{path},{angle},{mode:?},{elapsed:.3},{},{},{:.6},{worst:.4},{:.6},{},{cv:.6}",
                r.chart_count,
                verts.len(),
                mean / area,
                bad / area,
                r.repaired_triangles
            );
        }
        timings.sort_unstable_by(f64::total_cmp);
        let median = 0.5 * (timings[timings.len() / 2] + timings[(timings.len() - 1) / 2]);
        eprintln!(
            "{} 12 workers, n={repeat}, median={median:.3} ms, invalid_triangles=0, invalid_charts=0",
            if indexed { "map" } else { "unwrap" }
        );
        return Ok(());
    }
    if indexed || !path.ends_with(".uv") {
        return Err("expected .uv or .mesh fixture".into());
    }
    let count = u32::from_le_bytes(read(&mut f)?);
    if !(1..=65536).contains(&count) {
        return Err("invalid chart count".into());
    }
    let mut data = vec![];
    let mut total = 0usize;
    for _ in 0..count {
        let n = u32::from_le_bytes(read(&mut f)?);
        total += n as usize;
        if total > 1500000 || n == 0 || !n.is_multiple_of(3) {
            return Err("invalid corner count".into());
        }
        let weight = f64::from_le_bytes(read(&mut f)?);
        let points = (0..n)
            .map(|_| {
                Ok(DVec2::new(
                    f64::from_le_bytes(read(&mut f)?),
                    f64::from_le_bytes(read(&mut f)?),
                ))
            })
            .collect::<std::io::Result<Vec<_>>>()?;
        data.push(UvChart { points, weight });
    }
    if f.read(&mut [0])? != 0 {
        return Err("trailing fixture data".into());
    }
    let mut o = PackOptions::default();
    if let Some(v) = a.next() {
        o.max_seconds = v.parse()?
    }
    if let Some(v) = a.next() {
        o.workers = v.parse()?
    }
    let repeat = a.next().map(|v| v.parse::<u32>()).transpose()?.unwrap_or(1);
    let output = a.next();
    if repeat == 0 || a.next().is_some() {
        return Err("invalid repetition count or extra argument".into());
    }
    if output
        .as_ref()
        .is_some_and(|s| std::path::Path::new(s).exists())
    {
        return Err("output path already exists".into());
    }
    for pass in 0..repeat {
        let r = pack(&data, &o, &AtomicBool::new(false))?;
        println!(
            "{path},{count},{},{},{:.5},{},{},{:.3},{:.3},{:.3}",
            o.max_seconds,
            o.workers,
            r.fill_percent,
            r.attempts,
            r.completed,
            r.first_solution_ms,
            r.best_solution_ms,
            r.elapsed_ms
        );
        if let Some(p) = &output
            && pass + 1 == repeat
        {
            let mut out = BufWriter::new(File::create_new(p)?);
            for (c, t) in data.iter().zip(r.placements) {
                for &v in &c.points {
                    let q = t.transform_point(v, c.points[0]).as_vec2();
                    out.write_all(&q.x.to_le_bytes())?;
                    out.write_all(&q.y.to_le_bytes())?;
                }
            }
            out.flush()?;
        }
    }
    Ok(())
}
