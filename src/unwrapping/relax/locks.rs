//! The same chart-local constraints drive inspection and optimization.
use super::{Boundary, RelaxFace, RelaxOptions};
use crate::{
    MAX_TRIANGLES, check_cancel,
    error::{Result, UvError},
    unwrapping::topology::canonical_f64_bits,
};
use std::{collections::HashMap, sync::atomic::AtomicBool};

/// Conditions on one relaxation vertex. More than one lock can apply.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct VertexLock {
    /// At least one incident corner is marked in `RelaxFace::pins`.
    pub pinned: bool,
    /// An incident edge is marked in `RelaxFace::seams`.
    pub seam: bool,
    /// Multiple material slots meet along an edge in this chart.
    pub material_boundary: bool,
    /// More than two faces use the same UV edge.
    pub non_manifold_edge: bool,
    /// An edge has one incident face or more than two.
    pub boundary: bool,
    /// Fixed boundary mode applies without a soft override.
    pub fixed_boundary: bool,
    /// The solver applies a spring. A hard lock takes precedence.
    pub soft: bool,
}

impl VertexLock {
    pub fn is_fixed(&self) -> bool {
        self.pinned
            || self.seam
            || self.material_boundary
            || self.non_manifold_edge
            || self.fixed_boundary
    }
}

/// Vertices are numbered by first occurrence in input corner order.
#[derive(Debug)]
pub struct ChartLocks {
    pub vertices: Vec<VertexLock>,
    /// The three solver vertex indices for each input face.
    pub faces: Vec<[usize; 3]>,
}

/// Inspect the constraints for one chart without running the solver.
/// Coordinates and weld groups must match those passed to `relax_chart`.
/// This checks topology only. It does not predict whether an edit will pass.
pub fn vertex_locks(
    input: &[RelaxFace],
    opts: &RelaxOptions,
    token: &AtomicBool,
) -> Result<ChartLocks> {
    check_cancel(token)?;
    if !(1..=MAX_TRIANGLES).contains(&input.len()) {
        return Err(UvError::InvalidInput);
    }
    let mut keys = HashMap::new();
    let mut vertices = Vec::new();
    let mut edges = HashMap::new();
    let mut faces = Vec::with_capacity(input.len());
    for (t, tri) in input.iter().enumerate() {
        if t % 8192 == 0 {
            check_cancel(token)?;
        }
        if tri.points.iter().any(|p| !p.is_finite()) {
            return Err(UvError::InvalidInput);
        }
        let ids = std::array::from_fn(|k| {
            let key = (
                tri.weld.map_or(tri.vertices[k], |w| w[k]),
                tri.points[k].to_array().map(canonical_f64_bits),
            );
            let i = *keys.entry(key).or_insert_with(|| {
                vertices.push(VertexLock::default());
                vertices.len() - 1
            });
            vertices[i].pinned |= tri.pins & (1 << k) != 0;
            vertices[i].soft |= tri.soft & (1 << k) != 0;
            i
        });
        for k in 0..3 {
            let a = ids[k];
            let b = ids[(k + 1) % 3];
            let (count, slot) = edges
                .entry((a.min(b), a.max(b)))
                .or_insert((0usize, tri.material));
            *count += 1;
            for i in [a, b] {
                vertices[i].material_boundary |=
                    opts.lock_material_boundaries && *slot != tri.material;
                vertices[i].seam |= tri.seams & (1 << k) != 0;
            }
        }
        faces.push(ids);
    }
    for ((a, b), (count, _)) in edges {
        if count != 2 {
            for i in [a, b] {
                vertices[i].boundary = true;
                vertices[i].non_manifold_edge |= count > 2;
            }
        }
    }
    // Resolve springs only after every incident edge has contributed its locks.
    for v in &mut vertices {
        v.fixed_boundary = v.boundary && !v.soft && opts.boundary == Boundary::Fixed;
        v.soft = v.boundary && !v.is_fixed() && (v.soft || opts.boundary == Boundary::Soft);
    }
    Ok(ChartLocks { vertices, faces })
}
