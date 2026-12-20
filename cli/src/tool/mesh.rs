//! Lossless corner-order adapter for triangulated OBJ. No triangulation or geometric welding.
use super::{bad, read_json};
use crate::agent::{Failure, Result, check_cancel};
use glam::{DVec2, DVec3};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};
use uv_tools::{MAX_TRIANGLES, mapping::MAX_VERTICES};

#[derive(Default)]
pub struct Mesh {
    pub positions: Vec<DVec3>,
    pub indices: Vec<u32>,
    pub corners: Vec<DVec2>,
    pub tex_indices: Vec<u32>,
    pub materials: Vec<String>,
    pub slots: Vec<u32>,
    pub parts: Vec<String>,
    pub part_ids: Vec<u32>,
}
fn index(token: &str, count: usize) -> Result<u32> {
    let raw = token.parse::<i64>().map_err(|_| bad("Invalid OBJ index"))?;
    let i = if raw < 0 { count as i64 + raw } else { raw - 1 };
    if !(0..count as i64).contains(&i) {
        return Err(bad("OBJ index outside declared values"));
    }
    Ok(i as u32)
}
fn coords<const N: usize>(tokens: &[&str]) -> Result<[f64; N]> {
    if tokens.len() != N {
        return Err(bad("Unexpected OBJ coordinate count"));
    }
    let mut result = [0.; N];
    for (v, s) in result.iter_mut().zip(tokens) {
        *v = s
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .ok_or_else(|| bad("Expected finite OBJ coordinates"))?;
    }
    Ok(result)
}
impl Mesh {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let src = std::str::from_utf8(data)
            .map_err(|_| bad("OBJ must be UTF-8"))?
            .trim_start_matches('\u{feff}');
        let mut mesh = Self::default();
        let mut tex = Vec::new();
        let mut normals = 0usize;
        let mut material = String::new();
        let mut part = String::new();
        let mut object = String::new();
        let mut parts = HashMap::new();
        let mut slots = HashMap::new();
        for (line, raw) in src.lines().enumerate() {
            if line % 8192 == 0 {
                check_cancel()?
            }
            let mut tokens = raw.split('#').next().unwrap().split_whitespace();
            let Some(keyword) = tokens.next() else {
                continue;
            };
            let values: Vec<_> = tokens.collect();
            match keyword {
                "v" => mesh.positions.push(DVec3::from_array(coords(&values)?)),
                "vt" => tex.push(DVec2::from_array(coords(&values)?)),
                "vn" => {
                    coords::<3>(&values)?;
                    normals += 1
                }
                "usemtl" => material = values.join(" "),
                "f" => {
                    if values.len() != 3 {
                        return Err(bad("Expected a triangulated OBJ"));
                    }
                    let slot = *slots.entry(material.clone()).or_insert_with(|| {
                        mesh.materials.push(material.clone());
                        (mesh.materials.len() - 1) as u32
                    });
                    mesh.slots.push(slot);
                    let name = if part.is_empty() { &object } else { &part };
                    let id = *parts.entry(name.clone()).or_insert_with(|| {
                        mesh.parts.push(name.clone());
                        (mesh.parts.len() - 1) as u32
                    });
                    mesh.part_ids.push(id);
                    for v in values {
                        let mut parts = v.split('/');
                        mesh.indices
                            .push(index(parts.next().unwrap(), mesh.positions.len())?);
                        if let Some(t) = parts.next().filter(|s| !s.is_empty()) {
                            let t = index(t, tex.len())?;
                            mesh.tex_indices.push(t);
                            mesh.corners.push(tex[t as usize])
                        }
                        if let Some(n) = parts.next().filter(|s| !s.is_empty()) {
                            index(n, normals)?;
                        }
                        if parts.next().is_some() {
                            return Err(bad("Malformed face corner"));
                        }
                    }
                }
                "o" => {
                    object = values.join(" ");
                    part.clear()
                }
                "g" => part = values.join(" "),
                "s" | "mtllib" => (),
                _ => {
                    return Err(bad(format!(
                        "Unsupported OBJ directive on line {}",
                        line + 1
                    )));
                }
            }
            if mesh.slots.len() > MAX_TRIANGLES
                || mesh.positions.len() > MAX_VERTICES
                || tex.len() > MAX_VERTICES
            {
                return Err(bad("Mesh exceeds supported limits"));
            }
        }
        if mesh.indices.is_empty()
            || (!mesh.corners.is_empty() && mesh.corners.len() != mesh.indices.len())
        {
            return Err(bad("Expected triangles with either all or no UV indices"));
        }
        Ok(mesh)
    }
    pub fn seam_mask(&self, path: &Path) -> Result<Vec<u8>> {
        let requested: Vec<[u32; 2]> = read_json(path, "inputs.seams")?;
        let mut edges = HashSet::new();
        for [a, b] in requested {
            if a == b || !edges.insert((a.min(b), a.max(b))) {
                return Err(bad("Invalid or repeated seam edge"));
            }
        }
        let mut seen = HashSet::new();
        let mut mask = vec![0; self.slots.len()];
        for (face, tri) in self.indices.chunks_exact(3).enumerate() {
            for i in 0..3 {
                let (a, b) = (tri[i], tri[(i + 1) % 3]);
                let e = (a.min(b), a.max(b));
                if edges.contains(&e) {
                    mask[face] |= 1 << i;
                    seen.insert(e);
                }
            }
        }
        if seen != edges {
            return Err(bad("Seam must use an existing zero-based mesh edge"));
        }
        Ok(mask)
    }
    // An adjacent face may live outside a chart-local solve. Mark every
    // incident side, including split UVs and non-manifold edges.
    pub fn lock_material_edges(&self, mask: &mut [u8]) -> Result<()> {
        if self.materials.len() < 2 {
            return Ok(());
        }
        let edge = |t: &[u32], k: usize| {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            (a.min(b), a.max(b))
        };
        let mut slots = HashMap::new();
        for (i, tri) in self.indices.chunks_exact(3).enumerate() {
            if i % 8192 == 0 {
                check_cancel()?
            }
            for k in 0..3 {
                let first = slots.entry(edge(tri, k)).or_insert(Some(self.slots[i]));
                if *first != Some(self.slots[i]) {
                    *first = None
                }
            }
        }
        for (i, tri) in self.indices.chunks_exact(3).enumerate() {
            for k in 0..3 {
                if slots[&edge(tri, k)].is_none() {
                    mask[i] |= 1 << k
                }
            }
        }
        Ok(())
    }
    // PolyKeel emits one vt per corner even when both sides share the same UV.
    // Ordinary OBJ files can deliberately split UV indices at a coincident seam.
    pub fn chart_ids(&self, per_corner: bool, padding: f64) -> Result<Vec<i32>> {
        fn root(parents: &mut [usize], mut n: usize) -> usize {
            while parents[n] != n {
                parents[n] = parents[parents[n]];
                n = parents[n]
            }
            n
        }
        let mut parent: Vec<_> = (0..self.slots.len()).collect();
        let mut edges = HashMap::new();
        for (face, tri) in self.indices.chunks_exact(3).enumerate() {
            if face % 8192 == 0 {
                check_cancel()?
            }
            for i in 0..3 {
                let j = (i + 1) % 3;
                let (a, b) = (tri[i], tri[j]);
                let (first, second) = if a < b {
                    (3 * face + i, 3 * face + j)
                } else {
                    (3 * face + j, 3 * face + i)
                };
                let entry = edges
                    .entry((a.min(b), a.max(b)))
                    .or_insert((first, second, 0usize));
                entry.2 += 1;
                if entry.2 > 2 && padding > 0. {
                    return Err(Failure::invalid(
                        "CHART_IDS_REQUIRED",
                        "Provide chart IDs for non-manifold edges",
                    )
                    .at("inputs.chart_ids"));
                }
                if entry.2 != 2 {
                    continue;
                }
                let equal = |a: usize, b: usize| {
                    if per_corner {
                        self.corners[a] == self.corners[b]
                    } else {
                        self.tex_indices[a] == self.tex_indices[b]
                    }
                };
                if equal(entry.0, first) && equal(entry.1, second) {
                    let x = root(&mut parent, entry.0 / 3);
                    let y = root(&mut parent, face);
                    parent[x.max(y)] = x.min(y);
                }
            }
        }
        Ok((0..parent.len())
            .map(|i| root(&mut parent, i) as i32)
            .collect())
    }
}
