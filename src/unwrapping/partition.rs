//! Split along the growth frontier. Rejoin compatible neighbors in
//! independent pairs, longest common boundary first.
use super::{
    Scratch, SolverProfile,
    solver::{acceptable, refine_metric, solve_lscm},
    topology::{Face, Patch, Topology, grow_patch, weld_patch},
};
use crate::{check_cancel, error::Result, types::UnwrapMode};
use rayon::prelude::*;
use std::sync::{
    Mutex, MutexGuard,
    atomic::{AtomicBool, Ordering},
};

pub(super) type Part = (Patch, usize);

struct Workers<'a> {
    scratch: Vec<Mutex<Scratch>>,
    images: usize,
    profile: SolverProfile,
    token: &'a AtomicBool,
}
impl Workers<'_> {
    fn cancelled(&self) -> bool {
        self.token.load(Ordering::Relaxed)
    }
    // Never hold a scratch lock across a nested parallel operation.
    fn get(&self) -> MutexGuard<'_, Scratch> {
        let index = if self.scratch.len() == 1 {
            0
        } else {
            rayon::current_thread_index().unwrap()
        };
        let mut work = self.scratch[index].lock().unwrap();
        work.profile = self.profile;
        work.image.resize(self.images, (0, 0));
        work
    }
    fn map<T: Send, U: Send>(&self, items: Vec<T>, f: impl Fn(T) -> U + Send + Sync) -> Vec<U> {
        if self.scratch.len() == 1 || items.len() < 2 {
            items.into_iter().map(f).collect()
        } else {
            items.into_par_iter().map(f).collect()
        }
    }
}
// A successful join can leave separate images where the two fronts meet.
// Test the fully welded alternative first, but only within each UV vertex.
fn fit(
    mut patch: Patch,
    faces: &[Face],
    seams: bool,
    work: &mut Scratch,
    token: &AtomicBool,
) -> std::result::Result<Patch, Patch> {
    if patch.duplicates && patch.ids.len() > 2 {
        let mut welded = weld_patch(&patch, faces, None, work);
        if welded.uv.len() < patch.uv.len() {
            solve_lscm(&mut welded, faces, work, token);
            if acceptable(&welded, faces, seams, work, token) {
                return Ok(welded);
            }
        }
    }
    solve_lscm(&mut patch, faces, work, token);
    if patch.ids.len() == 1 || acceptable(&patch, faces, seams, work, token) {
        Ok(patch)
    } else {
        Err(patch)
    }
}

fn split_patch(
    patch: Patch,
    faces: &[Face],
    seams: bool,
    depth: usize,
    workers: &Workers,
) -> Vec<Part> {
    if workers.cancelled() {
        return vec![];
    }
    let mut work = workers.get();
    let patch = match fit(patch, faces, seams, &mut work, workers.token) {
        Ok(patch) => return vec![(patch, depth)],
        Err(patch) => patch,
    };
    // The growth order is breadth-first. Each half may have multiple
    // components, so develop every unvisited seed in that half.
    let step = if depth >= 16 {
        1
    } else {
        patch.ids.len().div_ceil(2)
    };
    let mut children = Vec::new();
    for part in patch.ids.chunks(step) {
        let stamp = work.allow(faces, part.iter().copied());
        for &seed in part {
            if work.allowed[seed] == stamp {
                children.push(grow_patch(faces, seed, &mut work, stamp, false, seams));
            }
        }
    }
    drop(work);
    let split = |child| split_patch(child, faces, seams, depth + 1, workers);
    if patch.ids.len() < 384 || workers.scratch.len() == 1 {
        children.into_iter().flat_map(split).collect()
    } else {
        children.into_par_iter().flat_map_iter(split).collect()
    }
}

#[derive(Default)]
struct Boundary {
    edges: Vec<(usize, usize, f64)>, // outgoing half-edge, opposite face, length
    links: Vec<(usize, f64)>,
    revision: u32,
}
impl Boundary {
    fn update(&mut self, a: usize, owner: &[usize]) {
        self.edges.retain(|&(_, face, _)| owner[face] != a);
        self.edges
            .sort_unstable_by_key(|&(e, face, _)| (owner[face], e));
        self.links.clear();
        for run in self.edges.chunk_by(|x, y| owner[x.1] == owner[y.1]) {
            let b = owner[run[0].1];
            if a < b {
                self.links.push((b, run.iter().map(|x| x.2).sum()))
            }
        }
    }
}
fn merge_patches(parts: &mut Vec<Part>, faces: &[Face], seams: bool, workers: &Workers) {
    let mut owner = vec![usize::MAX; faces.len()];
    let mut boundaries: Vec<Boundary> = parts.iter().map(|_| Boundary::default()).collect();
    for (a, (first, _)) in parts.iter().enumerate() {
        for &i in &first.ids {
            owner[i] = a
        }
    }
    for (i, face) in faces.iter().enumerate() {
        let a = owner[i];
        if a == usize::MAX {
            continue;
        }
        for k in 0..3 {
            if let Some((j, _)) = face.neighbor(k)
                && owner[j] != a
                && owner[j] != usize::MAX
            {
                boundaries[a]
                    .edges
                    .push((3 * i + k, j, face.p[k].distance(face.p[(k + 1) % 3])));
            }
        }
    }
    let mut failed = std::collections::BTreeSet::new();
    let mut dirty: Vec<_> = (0..parts.len()).collect();
    let mut busy = vec![false; parts.len()];
    let mut pairs = Vec::new();
    // Corner images split more often than legacy geometric welds. Allow
    // extra independent joins with the indexed per-face distortion limit.
    let rounds = match workers.profile {
        SolverProfile::Legacy => 16,
        SolverProfile::Indexed => 24,
    };
    for _ in 0..rounds {
        if workers.cancelled() {
            return;
        }
        dirty.sort_unstable();
        dirty.dedup();
        for a in dirty.drain(..) {
            boundaries[a].update(a, &owner)
        }
        pairs.clear();
        for (a, side) in boundaries.iter().enumerate() {
            for &(b, len) in &side.links {
                if parts[a].0.ids.len() + parts[b].0.ids.len() <= 1024
                    && !failed.contains(&(a, b, side.revision, boundaries[b].revision))
                {
                    pairs.push(((a, b), len))
                }
            }
        }
        pairs.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        busy.fill(false);
        let mut batch = vec![];
        for &((a, b), _) in &pairs {
            if !busy[a] && !busy[b] {
                busy[a] = true;
                busy[b] = true;
                batch.push((a, b))
            }
        }
        if batch.is_empty() {
            break;
        }
        batch.sort_unstable_by_key(|&(a, b)| {
            std::cmp::Reverse(parts[a].0.ids.len() + parts[b].0.ids.len())
        });
        let join = |&(a, b): &(usize, usize)| {
            if workers.cancelled() {
                return None;
            }
            let (first, second) = (&parts[a].0, &parts[b].0);
            let mut work = workers.get();
            let stamp = work.allow(faces, first.ids.iter().chain(&second.ids).copied());
            let seed = if first.ids.len() >= second.ids.len() {
                first.ids[0]
            } else {
                second.ids[0]
            };
            let combined = grow_patch(faces, seed, &mut work, stamp, false, seams);
            if combined.ids.len() != first.ids.len() + second.ids.len() {
                return None;
            }
            fit(combined, faces, seams, &mut work, workers.token).ok()
        };
        // Feed the largest pairs to idle workers first. Contiguous splits of
        // a sorted batch would leave one worker with several expensive jobs.
        let joined: Vec<_> = if workers.scratch.len() == 1 || batch.len() == 1 {
            batch.iter().map(join).collect()
        } else if parts[batch[0].0].0.ids.len() + parts[batch[0].1].0.ids.len() < 128 {
            batch.par_iter().map(join).collect()
        } else {
            let mut jobs: Vec<_> = batch
                .iter()
                .enumerate()
                .par_bridge()
                .map(|(i, pair)| (i, join(pair)))
                .collect();
            jobs.sort_unstable_by_key(|x| x.0);
            jobs.into_iter().map(|(_, v)| v).collect()
        };
        for ((a, b), item) in batch.into_iter().zip(joined) {
            if let Some(first) = item {
                for &i in &parts[b].0.ids {
                    owner[i] = a
                }
                parts[a] = (first, parts[a].1.max(parts[b].1));
                parts[b].0.ids.clear();
                boundaries[a].revision += 1;
                let removed = std::mem::take(&mut boundaries[b]);
                dirty.push(a);
                dirty.extend(removed.edges.iter().map(|e| owner[e.1]));
                boundaries[a].edges.extend(removed.edges);
            } else {
                failed.insert((a, b, boundaries[a].revision, boundaries[b].revision));
            }
        }
    }
    parts.retain(|first| !first.0.ids.is_empty())
}

fn artist_patch(patch: &Patch, topology: &Topology, workers: &Workers) -> Option<Patch> {
    let faces = &topology.faces;
    let mut work = workers.get();
    let mut candidate = weld_patch(patch, faces, Some(&topology.input_uv), &mut work);
    let signed: f64 = candidate
        .indices
        .iter()
        .map(|indices| {
            let [a, b, c] = indices.map(|i| candidate.uv[i]);
            (b - a).perp_dot(c - a)
        })
        .sum();
    if signed < 0. {
        for point in &mut candidate.uv {
            point.y = -point.y
        }
    }
    let original = candidate.uv.clone();
    solve_lscm(&mut candidate, faces, &mut work, workers.token);
    // Backtrack in source pixel space. Both endpoints have the same aspect.
    for pass in 0..=4 {
        if pass != 0 {
            for (point, &base) in candidate.uv.iter_mut().zip(&original) {
                *point = (*point + base) * 0.5
            }
        }
        if acceptable(&candidate, faces, true, &mut work, workers.token) {
            return Some(candidate);
        }
    }
    None
}

pub(super) fn develop(
    topology: &Topology,
    mode: UnwrapMode,
    profile: SolverProfile,
    count: usize,
    token: &AtomicBool,
) -> Result<Vec<Part>> {
    let faces = &topology.faces;
    let seams = mode != UnwrapMode::Auto;
    let mut order: Vec<_> = (0..faces.len()).filter(|&i| topology.selected[i]).collect();
    order.sort_unstable_by(|&a, &b| faces[b].area.total_cmp(&faces[a].area).then(a.cmp(&b)));
    let mut scratch = Scratch {
        image: vec![(0, 0); topology.images],
        ..Default::default()
    };
    let stamp = scratch.allow(faces, order.iter().copied());
    let mut patches = vec![];
    for seed in order {
        check_cancel(token)?;
        if scratch.allowed[seed] == stamp {
            patches.push(grow_patch(faces, seed, &mut scratch, stamp, true, seams))
        }
    }
    let workers = Workers {
        scratch: std::iter::once(Mutex::new(scratch))
            .chain((1..count).map(|_| Mutex::default()))
            .collect(),
        images: topology.images,
        profile,
        token,
    };
    let jobs = workers.map(patches, |patch| {
        if workers.cancelled() {
            return vec![];
        }
        if mode == UnwrapMode::Seams
            && let Some(solution) = artist_patch(&patch, topology, &workers)
        {
            return vec![(solution, 0)];
        }
        split_patch(patch, faces, seams, 0, &workers)
    });
    check_cancel(token)?;
    let mut parts: Vec<_> = jobs.into_iter().flatten().collect();
    merge_patches(&mut parts, faces, seams, &workers);
    check_cancel(token)?;
    let refine = |(patch, _): &mut Part| {
        if !workers.cancelled() {
            refine_metric(patch, faces, seams, &mut workers.get(), token)
        }
    };
    if count == 1 {
        parts.iter_mut().for_each(refine)
    } else {
        parts.par_iter_mut().for_each(refine)
    }
    check_cancel(token)?;
    Ok(parts)
}
