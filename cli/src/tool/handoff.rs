//! Verify the provider's v1 file contract. Never use an OBJ file digest as a model ID.
use super::{bad, mesh::Mesh, read_json};
use crate::agent::{Failure, Result, parse, regular_file};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Component, Path, PathBuf},
};

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub manifest: PathBuf,
    manifest_blake3: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    obj_channel: Option<String>,
    pub(super) part_id: String,
    pub(super) variant: String,
    topology_hash: String,
    geometry_hash: String,
    corner_map: Vec<u32>,
    #[serde(skip)]
    polygon_corners: Vec<(u32, u32)>,
}
#[derive(Deserialize)]
struct Corner {
    corner: u32,
    vertex: u32,
    source_face: u32,
    source_corner: u32,
    material_slot: String,
}
#[derive(Deserialize)]
struct Map {
    corners: Vec<Corner>,
    uv_channels: BTreeMap<String, Vec<[f64; 2]>>,
}

fn stale(message: &str) -> Failure {
    Failure::invalid("STALE_HANDOFF", message).at("inputs.mesh")
}
pub fn valid_id(s: &str) -> bool {
    let mut it = s.bytes();
    it.next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && it.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}
fn companion(root: &Path, name: &str, manifest: &Value) -> Result<PathBuf> {
    let path = Path::new(name);
    if name.contains(':')
        || path
            .components()
            .any(|p| !matches!(p, Component::Normal(_) | Component::CurDir))
    {
        return Err(bad("Companion path escapes the manifest directory"));
    }
    let file = root.join(name);
    regular_file(&file, "inputs.mesh")?;
    let file = file.canonicalize()?;
    if !file.starts_with(root) {
        return Err(bad("Unexpected companion link"));
    }
    if let Some(entries) = manifest["extensions"].get("outputs") {
        let item = entries
            .as_array()
            .and_then(|items| items.iter().find(|item| item["path"] == name))
            .ok_or_else(|| stale("Missing payload digest"))?;
        let data = fs::read(&file)?;
        if item["bytes"] != data.len() || item["blake3"] != blake3::hash(&data).to_hex().as_str() {
            return Err(stale("Companion length or BLAKE3 mismatch"));
        }
    }
    Ok(file)
}
pub(super) fn model_hash(mesh: &Mesh, geometry: bool) -> String {
    let mut h = blake3::Hasher::new();
    h.update(if geometry {
        b"TriMesh/geometry/v1"
    } else {
        b"TriMesh/topology/v1"
    });
    h.update(&(mesh.positions.len() as u64).to_le_bytes());
    h.update(&(mesh.slots.len() as u64).to_le_bytes());
    for i in &mesh.indices {
        h.update(&i.to_le_bytes());
    }
    if geometry {
        for p in &mesh.positions {
            for x in p.to_array() {
                h.update(&(if x == 0. { 0. } else { x }).to_le_bytes());
            }
        }
    }
    format!("blake3:{}", h.finalize().to_hex())
}

pub struct Loaded {
    pub mesh: Mesh,
    pub source: Option<Binding>,
    pub channel: Option<String>,
}
impl Loaded {
    pub fn read(path: &Path, selected: Option<&str>) -> Result<Self> {
        let data = fs::read(path)?;
        if !data.trim_ascii_start().starts_with(b"{") {
            let mesh = Mesh::parse(&data)?;
            let channel = (!mesh.corners.is_empty()).then(|| "uv0".to_owned());
            if selected.is_some() && selected != channel.as_deref() {
                return Err(channel_error());
            }
            return Ok(Self {
                mesh,
                source: None,
                channel,
            });
        }
        let doc = parse(&data, "inputs.mesh")?;
        if doc["schema_version"] != 1 || doc["kind"] != "uv_handoff_export" {
            return Err(bad("Expected a v1 UV handoff or a triangulated OBJ"));
        }
        let field = |name: &str| {
            doc[name]
                .as_str()
                .ok_or_else(|| bad(format!("Missing {name} in handoff")))
        };
        let part_id = field("part_id")?;
        let variant = field("variant")?;
        if !valid_id(part_id)
            || !matches!(variant, "default" | "high" | "low" | "collision" | "proxy")
        {
            return Err(bad("Invalid part ID or variant"));
        }
        if let Some(frame) = doc["extensions"].get("coordinates")
            && (frame["unit"] != "m"
                || frame["handedness"] != "RH"
                || frame["up"] != "+Y"
                || frame["forward"] != "+Z")
        {
            return Err(bad("Expected RH metres, +Y up and +Z forward"));
        }
        let manifest = path.canonicalize()?;
        let root = manifest.parent().unwrap();
        let obj = companion(root, field("mesh_path")?, &doc)?;
        let map_path = companion(root, field("corner_map_path")?, &doc)?;
        let mut mesh = Mesh::parse(&fs::read(obj)?)?;
        for part in &mut mesh.parts {
            if part.is_empty() {
                *part = part_id.to_owned()
            }
        }
        let n = mesh.indices.len();
        let topology_hash = model_hash(&mesh, false);
        let geometry_hash = model_hash(&mesh, true);
        if doc["corner_count"] != n
            || doc["topology_hash"] != topology_hash
            || doc["geometry_hash"] != geometry_hash
        {
            return Err(stale("Source topology, geometry or corner count changed"));
        }
        let map: Map = read_json(&map_path, "corner_map_path")?;
        if map.corners.len() != n {
            return Err(stale("Incomplete corner map"));
        }
        let mut seen = vec![false; n];
        let mut corner_map = Vec::with_capacity(n);
        let mut polygon_corners = Vec::with_capacity(n);
        for (i, c) in map.corners.iter().enumerate() {
            if c.corner as usize >= n
                || std::mem::replace(&mut seen[c.corner as usize], true)
                || c.vertex != mesh.indices[i]
                || mesh.materials[mesh.slots[i / 3] as usize] != c.material_slot
            {
                return Err(stale("Wrong or duplicate corner, vertex or material"));
            }
            corner_map.push(c.corner);
            polygon_corners.push((c.source_face, c.source_corner));
        }
        let mut declared = HashSet::new();
        for key in ["existing_uv_channels", "authored_uv_channels"] {
            if let Some(values) = doc.get(key) {
                for v in values
                    .as_array()
                    .ok_or_else(|| bad("Expected channel list"))?
                {
                    let id = v
                        .as_str()
                        .filter(|s| valid_id(s))
                        .ok_or_else(|| bad("Invalid channel ID"))?;
                    if !declared.insert(id) {
                        return Err(bad("Duplicate channel ID"));
                    }
                }
            }
        }
        if declared.len() != map.uv_channels.len()
            || map
                .uv_channels
                .iter()
                .any(|(k, uv)| !declared.contains(k.as_str()) || uv.len() != n)
        {
            return Err(stale("UV names or lengths differ from the corner map"));
        }
        let matching: Vec<_> = map
            .uv_channels
            .iter()
            .filter(|(_, uv)| {
                uv.iter()
                    .copied()
                    .eq(mesh.corners.iter().map(|v| v.to_array()))
            })
            .map(|(name, _)| name.as_str())
            .collect();
        let channel = match selected {
            Some(id) if matching.contains(&id) => Some(id.to_owned()),
            Some(_) => return Err(channel_error()),
            None if matching.len() == 1 => Some(matching[0].into()),
            None if mesh.corners.is_empty() && declared.is_empty() => None,
            None => return Err(channel_error()),
        };
        let source = Binding {
            manifest,
            manifest_blake3: blake3::hash(&data).to_hex().to_string(),
            obj_channel: channel.clone(),
            part_id: part_id.into(),
            variant: variant.into(),
            topology_hash,
            geometry_hash,
            corner_map,
            polygon_corners,
        };
        Ok(Self {
            mesh,
            source: Some(source),
            channel,
        })
    }
}
fn channel_error() -> Failure {
    Failure::invalid(
        "UV_CHANNEL_MISMATCH",
        "Requested channel is missing, ambiguous or differs from OBJ face UVs",
    )
    .at("inputs.mesh")
}
impl Binding {
    pub fn restore(&mut self, base: &Path, n: usize) -> Result<()> {
        self.manifest = base.join(&self.manifest);
        regular_file(&self.manifest, "source.manifest")?;
        self.manifest = self.manifest.canonicalize()?;
        let current = Loaded::read(&self.manifest, self.obj_channel.as_deref())?
            .source
            .ok_or_else(|| stale("Expected original handoff"))?;
        self.polygon_corners = current.polygon_corners.clone();
        if *self != current || n != self.corner_map.len() {
            return Err(stale("Chart binding no longer matches handoff"));
        }
        Ok(())
    }
    pub fn relocate(&mut self, stage: &Path) -> Result<()> {
        let mut path = PathBuf::new();
        let dir = stage.canonicalize()?;
        for parent in dir.ancestors() {
            if let Ok(tail) = self.manifest.strip_prefix(parent) {
                self.manifest = path.join(tail).to_string_lossy().replace('\\', "/").into();
                break;
            }
            path.push("..");
        }
        Ok(())
    }
    pub fn attachment(&self, channel: &str, corners: &[[f64; 2]]) -> Result<Value> {
        let mut previous = HashMap::new();
        for (&key, &uv) in self.polygon_corners.iter().zip(corners) {
            if previous.insert(key, uv).is_some_and(|old| old != uv) {
                return Err(Failure::invalid(
                    "UV_MAPPING_AMBIGUOUS",
                    "One polygon corner has conflicting coordinates",
                ));
            }
        }
        let mut h = blake3::Hasher::new();
        for i in &self.corner_map {
            h.update(&i.to_le_bytes());
        }
        Ok(
            json!({"schema_version":1,"kind":"uv_attachment","part_id":self.part_id,"variant":self.variant,
            "source_topology_hash":self.topology_hash,"source_geometry_hash":self.geometry_hash,
            "channel":channel,"encoding":"float32x2","indexing":"corner","corner_map":self.corner_map,
            "corner_mapping_hash":format!("blake3:{}",h.finalize().to_hex()),"data":corners,"source_tool":"UVKeel"}),
        )
    }
}
