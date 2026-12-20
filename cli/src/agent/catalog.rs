//! Standalone help. Feature IDs only select embedded text, never filesystem paths.
use super::{Failure, Result, tool};
use serde_json::{Value, json};

pub(super) const INDEX: &str = "docs/usage.md";

struct Guide {
    name: &'static str,
    doc: &'static str,
    markdown: &'static str,
}

impl Guide {
    fn description(&self) -> &'static str {
        self.markdown
            .lines()
            .skip(1)
            .find(|line| !line.trim().is_empty())
            .unwrap_or_default()
    }

    fn entry(&self) -> Value {
        let kind = match self.name {
            "describe" => "command",
            "rust" | "c_abi" => "library",
            name if tool::OPS.contains(&name) => "operation",
            _ => "capability",
        };
        json!({
            "name": self.name,
            "doc": self.doc,
            "kind": kind,
            "title": self.markdown.lines().next().unwrap_or_default().trim_start_matches("# "),
            "description": self.description(),
            "available": true
        })
    }
}

macro_rules! guides {
    ($($id:literal),+ $(,)?) => {
        &[$(Guide {
            name: $id,
            doc: concat!("docs/features/", $id, ".md"),
            markdown: include_str!(concat!("../../../docs/features/", $id, ".md")),
        }),+]
    };
}

const GUIDES: &[Guide] = guides![
    "describe",
    "file_jobs",
    "stdin",
    "cpu",
    "corner_uvs",
    "uv_attachment",
    "unwrap",
    "map",
    "align",
    "chart_transforms",
    "trim",
    "stack",
    "quality",
    "chart_quality",
    "relax",
    "selective_relax",
    "vertex_locks",
    "shared",
    "shared_elements",
    "select",
    "element_selection",
    "pack",
    "pack_groups",
    "pinned_charts",
    "border_px",
    "layout_svg",
    "overlay",
    "check",
    "layout_check",
    "layout_reuse",
    "layout_changes",
    "regions",
    "uv_regions",
    "rust",
    "c_abi",
];

fn find(name: &str) -> Option<&'static Guide> {
    GUIDES.iter().find(|guide| guide.name == name)
}

/// Use the same one-line description in terminal help and schema discovery.
pub(super) fn summary(name: &str) -> &'static str {
    find(name).map(Guide::description).unwrap_or_default()
}

pub(super) fn describe(mut reply: Value, name: Option<&str>) -> Result<Value> {
    reply["release_tag"] = json!(option_env!("KEEL_RELEASE_TAG"));
    reply["index"] = json!(INDEX);
    if let Some(id) = name {
        let guide = find(id).ok_or_else(|| {
            Failure::invalid("UNKNOWN_FEATURE", "See describe --features --json").at("feature")
        })?;
        reply["feature"] = guide.entry();
        reply["markdown"] = json!(guide.markdown);
    } else {
        reply["features"] = Value::Array(GUIDES.iter().map(Guide::entry).collect());
    }
    Ok(reply)
}
