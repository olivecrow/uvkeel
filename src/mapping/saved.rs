//! Reuse the mapping edit pipeline without projecting, repartitioning or packing.
use super::{
    Align, MapMode, MapOptions, MapResult, MeshInput, Stack, Topology, edit, strip,
    topology::{continuous, next},
};
use crate::{
    MAX_TRIANGLES, check_cancel,
    error::{Result, UvError},
    unwrapping::topology::canonical_f64_bits,
};
use glam::DVec2;
use std::{collections::HashMap, sync::atomic::AtomicBool};

/// Ordered saved corners. Use -1 for untouched faces. All faces of a chart
/// must be selected together. IDs may be sparse and are never array indices.
pub struct ChartEdit<'a> {
    pub corners: &'a [DVec2],
    pub chart_ids: &'a [i32],
    pub weld_groups: Option<&'a [u32]>,
    pub mesh: Option<MeshInput<'a>>,
}

fn selected(ids: &[i32]) -> Result<Vec<Vec<usize>>> {
    if !(1..=MAX_TRIANGLES).contains(&ids.len()) {
        return Err(UvError::InvalidInput);
    }
    let mut index = HashMap::new();
    let mut charts = Vec::new();
    for (i, &id) in ids.iter().enumerate() {
        if id == -1 {
            continue;
        }
        if id < 0 {
            return Err(UvError::InvalidInput);
        }
        let at = *index.entry(id).or_insert_with(|| {
            charts.push(Vec::new());
            charts.len() - 1
        });
        charts[at].push(i);
    }
    if charts.is_empty() {
        return Err(UvError::InvalidInput);
    }
    Ok(charts)
}

// Without geometry, pair only exact opposing UV half-edges within the same
// saved chart. Coincident split images retain their authored weld labels.
fn boundaries(input: &ChartEdit<'_>, token: &AtomicBool) -> Result<Vec<bool>> {
    let mut edges = HashMap::new();
    let mut open = vec![true; input.corners.len()];
    let key = |i: usize| {
        (
            input.corners[i].to_array().map(canonical_f64_bits),
            input.weld_groups.map_or(0, |g| g[i]),
        )
    };
    for e in 0..open.len() {
        if e % 8192 == 0 {
            check_cancel(token)?;
        }
        let id = input.chart_ids[e / 3];
        if id < 0 {
            continue;
        }
        let (a, b) = (key(e), key(next(e)));
        if let Some(other) = edges.remove(&(id, b, a)) {
            open[other] = false;
            open[e] = false;
        } else {
            edges.insert((id, a, b), e);
        }
    }
    Ok(open)
}

/// Edit normalized UVs in pixel space. For local units use size [1,1] and
/// omit texture-specific settings. Only the edit fields of MapOptions apply.
pub fn align_charts(input: ChartEdit<'_>, c: &MapOptions, token: &AtomicBool) -> Result<MapResult> {
    check_cancel(token)?;
    c.validate()?;
    let n = input.chart_ids.len();
    if n > MAX_TRIANGLES
        || input.corners.len() != 3 * n
        || input.weld_groups.is_some_and(|g| g.len() != 3 * n)
        || input
            .corners
            .iter()
            .any(|p| !p.is_finite() || !(*p * c.size()).is_finite())
        || c.active_edge.is_some() && c.align != Align::Rectify
    {
        return Err(UvError::InvalidInput);
    }
    let charts = selected(input.chart_ids)?;
    let mut out = MapResult {
        chart_ids: input.chart_ids.to_vec(),
        charts: charts.len(),
        uvs: input.corners.iter().map(|p| *p * c.size()).collect(),
        groups: input.weld_groups.unwrap_or_default().to_vec(),
        ..Default::default()
    };
    let weld = |a: usize, b: usize| input.weld_groups.is_none_or(|g| g[a] == g[b]);
    let topology = if let Some(m) = input.mesh {
        if m.positions.len() > super::MAX_VERTICES || m.indices.len() != 3 * n {
            return Err(UvError::InvalidInput);
        }
        let selection: Vec<_> = input
            .chart_ids
            .iter()
            .map(|&id| u8::from(id >= 0))
            .collect();
        // Topology reserves per-vertex destinations for omitted faces.
        // Their actual per-corner values are copied from input below.
        let unused = vec![DVec2::ZERO; m.positions.len()];
        let mesh = MeshInput {
            positions: m.positions,
            indices: m.indices,
            selected: Some(&selection),
            dest_uv: Some(&unused),
            ..Default::default()
        };
        let mut t = Topology::new(
            mesh,
            &MapOptions {
                mapping: MapMode::Faces,
                ..Default::default()
            },
            token,
        )?;
        t.restrict(
            |_| true,
            |a, b| continuous(&out, a, b) && weld(a, next(b)) && weld(next(a), b),
        );
        Some(t)
    } else {
        None
    };
    if c.align == Align::Rectify {
        strip::rectify(
            topology.as_ref().ok_or(UvError::InvalidInput)?,
            c,
            &mut out,
            token,
        )?;
        // Rectification may split an irregular patch. Saved chart identity
        // forbids a new partition, even when all faces could form quads.
        if charts.iter().any(|faces| {
            faces
                .iter()
                .any(|&f| out.chart_ids[f] != out.chart_ids[faces[0]])
        }) {
            return Err(UvError::StripRejected);
        }
        out.chart_ids.copy_from_slice(input.chart_ids);
    }
    let boundary =
        if topology.is_none() && (c.align == Align::LongestEdge || c.stack != Stack::None) {
            Some(boundaries(&input, token)?)
        } else {
            None
        };
    let surface = edit::Surface {
        topology: topology.as_ref(),
        boundary: boundary.as_deref(),
    };
    edit::apply(
        surface,
        c,
        &charts,
        &mut out,
        &mut edit::StackIndex::default(),
        token,
    )?;
    for (e, p) in out.uvs.iter_mut().enumerate() {
        if input.chart_ids[e / 3] < 0 {
            *p = input.corners[e];
        } else {
            *p /= c.size();
        }
        if !p.is_finite() {
            return Err(UvError::InvalidInput);
        }
    }
    Ok(out)
}

#[derive(Clone, Copy)]
pub enum Anchor {
    Min,
    Center,
    Max,
}
#[derive(Default)]
pub struct Placement {
    pub axes: [Option<Anchor>; 2],
    pub snap_px: Option<f64>,
}

/// Translate each whole island. Align requested anchors to the combined
/// bounds and snap anchors (minimum on unconstrained axes) to a pixel grid.
pub fn place_charts(
    uv: &mut [DVec2],
    ids: &[i32],
    size: DVec2,
    placement: &Placement,
    token: &AtomicBool,
) -> Result<()> {
    check_cancel(token)?;
    if ids.len() > MAX_TRIANGLES
        || uv.len() != 3 * ids.len()
        || !size.is_finite()
        || size.min_element() <= 0.
        || placement.snap_px.is_some_and(|s| !s.is_finite() || s <= 0.)
        || uv.iter().any(|p| !p.is_finite())
    {
        return Err(UvError::InvalidInput);
    }
    let charts = selected(ids)?;
    let bounds: Vec<_> = charts.iter().map(|faces| edit::bounds(faces, uv)).collect();
    let (min, max) = bounds.iter().fold(
        (DVec2::INFINITY, DVec2::NEG_INFINITY),
        |(lo, hi), &(a, b)| (lo.min(a), hi.max(b)),
    );
    for (faces, (lo, hi)) in charts.iter().zip(bounds) {
        check_cancel(token)?;
        let mut delta = DVec2::ZERO;
        for k in 0..2 {
            let anchor = |a: DVec2, b: DVec2| match placement.axes[k] {
                Some(Anchor::Center) => (a[k] + b[k]) * 0.5,
                Some(Anchor::Max) => b[k],
                _ => a[k],
            };
            let from = anchor(lo, hi);
            let mut to = if placement.axes[k].is_some() {
                anchor(min, max)
            } else {
                from
            };
            if let Some(grid) = placement.snap_px {
                to = (to * size[k] / grid).round() * grid / size[k];
            }
            delta[k] = to - from;
        }
        for &i in faces {
            for p in &mut uv[3 * i..3 * i + 3] {
                *p += delta;
                if !p.is_finite() {
                    return Err(UvError::InvalidInput);
                }
            }
        }
    }
    Ok(())
}
