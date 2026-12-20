//! Standalone help. Feature IDs only select embedded text, never filesystem paths.
use super::{Failure, Result};
use serde_json::{Value, json};

pub(super) const INDEX: &str = "docs/usage.md";

struct Guide {
    name: &'static str,
    doc: &'static str,
    markdown: &'static str,
}

impl Guide {
    fn entry(&self) -> Value {
        json!({
            "name": self.name,
            "doc": self.doc,
            "description": self.markdown.lines().nth(2).unwrap_or_default(),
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
    "pack",
    "check",
    "rust",
    "c_abi",
];

pub(super) fn describe(mut reply: Value, name: Option<&str>) -> Result<Value> {
    reply["release_tag"] = json!(option_env!("KEEL_RELEASE_TAG"));
    reply["index"] = json!(INDEX);
    if let Some(id) = name {
        let guide = GUIDES
            .iter()
            .find(|guide| guide.name == id)
            .ok_or_else(|| {
                Failure::invalid("UNKNOWN_FEATURE", "See describe --features --json").at("feature")
            })?;
        reply["feature"] = guide.entry();
        reply["markdown"] = json!(guide.markdown);
    } else {
        reply["features"] = Value::Array(GUIDES.iter().map(Guide::entry).collect());
    }
    Ok(reply)
}
