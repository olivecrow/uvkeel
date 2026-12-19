//! Recover convex quads and transport an integer lattice across opposite sides.
use super::{
    MapMode, MapOptions, MapResult, Result, StripFallback, Topology,
    topology::{continuous, next, threshold},
};
use crate::unwrapping::topology::NONE;
use crate::{check_cancel, error::UvError};
use glam::{DVec2, DVec3, IVec2 as Cell};
use rayon::ThreadPool;
use smallvec::SmallVec;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::AtomicBool;

#[derive(Clone, Copy)]
struct Quad {
    edge: [usize; 4],
    score: f64,
}
fn point(t: &Topology, e: usize) -> DVec3 {
    t.mesh.faces[e / 3].p[e % 3]
}
fn candidate(t: &Topology, a: usize, b: usize) -> Option<Quad> {
    let (f, g) = (&t.mesh.faces[a / 3], &t.mesh.faces[b / 3]);
    let normal = f.normal.dot(g.normal);
    if normal < 0.88 {
        return None;
    }
    let edge = [next(a), next(next(a)), next(b), next(next(b))];
    let mut ids = edge.map(|e| t.geom[e]);
    ids.sort_unstable();
    if ids.windows(2).any(|w| w[0] == w[1]) {
        return None;
    }
    let p = edge.map(|e| point(t, e));
    let d: [DVec3; 4] = std::array::from_fn(|j| p[(j + 1) % 4] - p[j]);
    let len = d.map(DVec3::length);
    let u = d.map(DVec3::normalize);
    let n = (f.normal + g.normal).normalize();
    let mut corners = 0.;
    for j in 0..4 {
        let v = u[(j + 1) % 4];
        if u[j].cross(v).dot(n) < 0.18 {
            return None;
        }
        corners += 1. - u[j].dot(v).abs();
    }
    let ratio = |x: f64, y: f64| x.min(y) / x.max(y);
    let parallel = -0.5 * (u[0].dot(u[2]) + u[1].dot(u[3]));
    let opposite = 0.5 * (ratio(len[0], len[2]) + ratio(len[1], len[3]));
    let diagonal = ratio(p[0].distance(p[2]), p[1].distance(p[3]));
    let planar = 1. - (p[3] - p[0]).dot(f.normal).abs() / len[3];
    let score = 0.15 * normal
        + 0.20 * parallel
        + 0.15 * opposite
        + 0.15 * diagonal
        + 0.065 * corners
        + 0.09 * planar;
    (score >= 0.74 && parallel > 0.55).then_some(Quad { edge, score })
}
fn recover(t: &Topology, token: &AtomicBool) -> Result<Vec<Quad>> {
    let n = t.mesh.faces.len();
    let mut choices = vec![[None; 3]; n];
    let mut quads = vec![];
    for (a, b) in t.links() {
        check_cancel(token)?;
        if let Some(q) = candidate(t, a, b) {
            choices[a / 3][a % 3] = Some((b / 3, quads.len()));
            choices[b / 3][b % 3] = Some((a / 3, quads.len()));
            quads.push(q);
        }
    }
    let mut paired = vec![None; n];
    let mut best = vec![None; n];
    // Lock confident mutual choices first. Unresolved pairs get two local
    // passes using the opposite rails of already confirmed neighbors.
    for pass in 0..3 {
        for (i, list) in choices.iter().enumerate() {
            if i % 4096 == 0 {
                check_cancel(token)?;
            }
            if paired[i].is_some() {
                continue;
            }
            let mut ranked = SmallVec::<[(f64, usize, usize); 3]>::new();
            for &(j, k) in list.iter().flatten() {
                if paired[j].is_some() {
                    continue;
                }
                let q = quads[k];
                let mut score = q.score;
                if pass != 0 {
                    for (s, &e) in q.edge.iter().enumerate() {
                        let r = t.mesh.faces[e / 3].adj[e % 3] as usize;
                        if let Some(Some(&other)) = paired.get(r / 3).map(Option::as_ref) {
                            let p: Quad = quads[other];
                            if let Some(h) = p.edge.iter().position(|&x| x == r) {
                                let rail = |quad: Quad, i: usize| {
                                    (point(t, quad.edge[(i + 2) % 4])
                                        - point(t, quad.edge[(i + 1) % 4]))
                                    .normalize()
                                };
                                score += 0.09 * rail(q, s).dot(rail(p, h)).abs();
                            }
                        }
                    }
                }
                ranked.push((score, j, k))
            }
            ranked.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
            best[i] = ranked.first().and_then(|&(s, j, k)| {
                (ranked.len() == 1 || s - ranked[1].0 > if pass == 0 { 0.04 } else { 0.012 })
                    .then_some((j, k))
            });
        }
        for (i, &pick) in best.iter().enumerate() {
            if let Some((j, k)) = pick
                && i < j
                && paired[i].is_none()
                && paired[j].is_none()
                && best[j] == Some((i, k))
            {
                paired[i] = Some(k);
                paired[j] = Some(k);
            }
        }
    }
    // Bounded rematch: replace a weak pair with two strong, unambiguous pairs.
    for i in 0..n {
        if paired[i].is_some() {
            continue;
        }
        let mut options = choices[i]
            .iter()
            .flatten()
            .filter(|x| paired[x.0].is_some());
        let Some(&(j, k)) = options.next() else {
            continue;
        };
        if options.next().is_some() || quads[k].score < 0.9 {
            continue;
        }
        let old = paired[j].unwrap();
        let q = quads[old];
        let h = if q.edge[0] / 3 == j {
            q.edge[2] / 3
        } else {
            q.edge[0] / 3
        };
        let mut free = choices[h]
            .iter()
            .flatten()
            .filter(|&&(l, m)| l != i && paired[l].is_none() && quads[m].score >= 0.9);
        if let Some(&(l, m)) = free.next()
            && free.next().is_none()
            && quads[k].score.min(quads[m].score) + 0.015 >= q.score
        {
            paired[i] = Some(k);
            paired[j] = Some(k);
            paired[h] = Some(m);
            paired[l] = Some(m);
        }
    }
    Ok(quads
        .into_iter()
        .enumerate()
        .filter_map(|(k, q)| (paired[q.edge[0] / 3] == Some(k)).then_some(q))
        .collect())
}

fn lattice(start: Cell, step: Cell, side: usize) -> [Cell; 4] {
    let v = Cell::new(-step.y, step.x);
    let mut p = [start, start + step, start + step + v, start + v];
    p.rotate_right(side);
    p
}
fn distances(lengths: &BTreeMap<i32, (f64, u32)>) -> BTreeMap<i32, f64> {
    let mut at = BTreeMap::new();
    let mut sum = 0.;
    for (&i, &(s, n)) in lengths {
        at.insert(i, sum);
        sum += s / n as f64;
        at.insert(i + 1, sum);
    }
    at
}
// A branch changes the occupied span of a row. Split it there, without
// imposing a seam between consecutive rows of a complete rectangular grid.
fn rectangles(ids: &mut [usize], cells: &[Option<[Cell; 4]>]) -> Vec<Vec<usize>> {
    let origin = |i: usize| {
        let p = cells[i].unwrap();
        p[0].min(p[2])
    };
    let (lo, hi) = ids.iter().fold((Cell::MAX, Cell::MIN), |(lo, hi), &i| {
        let p = origin(i);
        (lo.min(p), hi.max(p))
    });
    let size = hi - lo + Cell::ONE;
    if size.x as usize * size.y as usize == ids.len() {
        return vec![ids.to_vec()];
    }
    ids.sort_unstable_by_key(|&i| {
        let p = origin(i);
        (p.y, p.x)
    });
    let mut parts = Vec::<Vec<usize>>::new();
    let mut last = BTreeMap::<_, (i32, usize)>::new();
    for run in ids.chunk_by(|&a, &b| origin(b) == origin(a) + Cell::X) {
        let p = origin(run[0]);
        let key = (p.x, run.len());
        let k = match last.get(&key) {
            Some(&(y, k)) if y + 1 == p.y => k,
            _ => {
                parts.push(vec![]);
                parts.len() - 1
            }
        };
        parts[k].extend_from_slice(run);
        last.insert(key, (p.y, k));
    }
    parts
}
fn grid(
    t: &Topology,
    c: &MapOptions,
    out: &mut MapResult,
    existing: Option<&[DVec2]>,
    token: &AtomicBool,
) -> Result<()> {
    let mut quads = recover(t, token)?;
    quads.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut seed = None;
    if let Some((a, b)) = t.active(c.active_edge)? {
        for (i, q) in quads.iter().enumerate() {
            for (s, &e) in q.edge.iter().enumerate() {
                let p = (t.geom[e], t.geom[next(e)]);
                if p == (a, b) || p == (b, a) {
                    seed = Some((i, s, p == (a, b)));
                    break;
                }
            }
            if seed.is_some() {
                break;
            }
        }
        if let Some((i, _, _)) = seed {
            quads.swap(0, i)
        } else {
            return Err(UvError::InvalidActiveEdge);
        }
    }
    let mut side = vec![None; t.geom.len()];
    for (i, q) in quads.iter().enumerate() {
        for (s, &e) in q.edge.iter().enumerate() {
            side[e] = Some((i, s))
        }
    }
    let across = |e: usize| {
        let r = t.mesh.faces[e / 3].adj[e % 3];
        if r == NONE
            || t.mesh.faces[e / 3]
                .normal
                .dot(t.mesh.faces[r as usize / 3].normal)
                < 0.25
        {
            return None;
        }
        side[r as usize]
    };
    let mut cells = vec![None; quads.len()];
    let mut queue = vec![];
    for (root, q) in quads.iter().enumerate() {
        if cells[root].is_some() {
            continue;
        }
        let (s, forward) = if let Some((_, s, forward)) = seed.take() {
            (s, forward)
        } else {
            let count = |s| {
                [s, (s + 2) % 4]
                    .into_iter()
                    .filter(|&j| across(q.edge[j]).is_some())
                    .count()
            };
            let length = |j: usize| point(t, q.edge[j]).distance(point(t, q.edge[j + 1]));
            let s =
                usize::from(count(0) > count(1) || count(0) == count(1) && length(1) > length(0));
            (s, true)
        };
        cells[root] = Some(lattice(
            Cell::ZERO,
            if forward { Cell::X } else { -Cell::X },
            s,
        ));
        queue.clear();
        queue.push(root);
        let mut occupied = BTreeSet::new();
        let cell_key = |p: [Cell; 4]| p[0].min(p[2]).to_array();
        occupied.insert(cell_key(cells[root].unwrap()));
        let mut cursor = 0;

        while cursor < queue.len() {
            if cursor % 4096 == 0 {
                check_cancel(token)?;
            }
            let i = queue[cursor];
            cursor += 1;
            let p = cells[i].unwrap();
            for (s, &e) in quads[i].edge.iter().enumerate() {
                let (a, b) = (p[s], p[(s + 1) % 4]);
                if let Some((n, h)) = across(e)
                    && cells[n].is_none()
                {
                    let other = lattice(b, a - b, h);
                    if occupied.insert(cell_key(other)) {
                        cells[n] = Some(other);
                        queue.push(n)
                    }
                }
            }
        }
        for queue in rectangles(&mut queue, &cells) {
            check_cancel(token)?;
            let mut steps: [BTreeMap<i32, (f64, u32)>; 2] = Default::default();
            for &i in &queue {
                let p = cells[i].unwrap();
                for (s, &e) in quads[i].edge.iter().enumerate() {
                    let (a, b) = (p[s], p[(s + 1) % 4]);
                    let k = usize::from(a.x == b.x);
                    let entry = steps[k].entry(a[k].min(b[k])).or_default();
                    entry.0 += existing.map_or_else(
                        || point(t, e).distance(point(t, next(e))) * c.pixels_per_metre,
                        |uv| uv[e].distance(uv[next(e)]),
                    );
                    entry.1 += 1;
                }
            }
            let [x, y] = steps.each_ref().map(distances);
            let mut center = DVec2::ZERO;
            if let Some(uv) = existing {
                for &i in &queue {
                    for (e, p) in quads[i].edge.into_iter().zip(cells[i].unwrap()) {
                        center += uv[e] - DVec2::new(x[&p.x], y[&p.y]);
                    }
                }
                center /= (4 * queue.len()) as f64;
            }
            for &i in &queue {
                let p = cells[i]
                    .unwrap()
                    .map(|p| DVec2::new(x[&p.x], y[&p.y]) + center);
                for (s, e) in quads[i].edge.into_iter().enumerate() {
                    out.chart_ids[e / 3] = out.strip_count as i32;
                    out.uvs[e] = p[s];
                    out.uvs[next(e)] = p[(s + 1) % 4];
                }
            }
            out.strip_count += 1;
        }
    }
    out.recovered_quads = quads.len();
    out.fallback_triangles =
        t.mesh.selected.iter().filter(|&&x| x).count() - 2 * out.recovered_quads;
    Ok(())
}

pub(super) fn straighten(
    t: &Topology,
    c: &MapOptions,
    pool: Option<&ThreadPool>,
    token: &AtomicBool,
) -> Result<MapResult> {
    let mut out = MapResult::empty(t.mesh.faces.len());
    grid(t, c, &mut out, None, token)?;
    if out.fallback_triangles > 0 {
        if c.fallback == StripFallback::Reject {
            return Err(UvError::StripRejected);
        }
        let mut rest = t.clone();
        let threshold = threshold(c);
        rest.restrict(
            |i| out.chart_ids[i] < 0,
            |a, b| {
                t.mesh.faces[a / 3].normal.dot(t.mesh.faces[b / 3].normal) + 4. * f64::EPSILON
                    >= threshold
            },
        );
        let fallback = if c.fallback == StripFallback::Unwrap {
            super::unwrap_pixels(&rest, c, pool, token)?
        } else {
            super::project::project(
                &rest,
                &MapOptions {
                    mapping: MapMode::Faces,
                    ..c.clone()
                },
                pool,
                token,
            )?
        };
        out.repaired_triangles = fallback.repaired_triangles;
        out.repaired_area = fallback.repaired_area;
        for (i, &id) in fallback.chart_ids.iter().enumerate() {
            if id >= 0 {
                out.chart_ids[i] = out.strip_count as i32 + id;
                out.uvs[3 * i..3 * i + 3].copy_from_slice(&fallback.uvs[3 * i..3 * i + 3]);
            }
        }
    }
    Ok(out)
}
pub(super) fn rectify(
    t: &Topology,
    c: &MapOptions,
    out: &mut MapResult,
    token: &AtomicBool,
) -> Result<()> {
    let mut local = t.clone();
    local.restrict(|_| true, |a, b| continuous(out, a, b));
    let mut result = MapResult::empty(t.mesh.faces.len());
    grid(&local, c, &mut result, Some(&out.uvs), token)?;
    if result.fallback_triangles != 0 {
        return Err(UvError::StripRejected);
    }
    out.chart_ids = result.chart_ids;
    out.uvs = result.uvs;
    out.recovered_quads = result.recovered_quads;
    out.strip_count = result.strip_count;
    Ok(())
}
