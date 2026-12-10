use std::collections::BTreeMap;

use acacia_editor::state::EditorState;
use acacia_tween::TweenClip;
use acacia_value::{Value, ValueShape};

use super::{EditorProjectError, TweenDocument, inspector::label, invalid, view};
use crate::motion_paths::MotionKey;

pub(crate) struct TweenPreviewAsset {
    pub asset_id: String,
    pub revision: String,
    pub clip: TweenClip,
    pub targets: BTreeMap<String, ValueShape>,
    /// The clips that animate a 2D or 3D vector to a value, the candidates
    /// for keys on a motion path.
    pub keys: Vec<MotionKey>,
}

pub(crate) fn selected_tween_preview_asset(state: &EditorState) -> Result<TweenPreviewAsset, EditorProjectError> {
    let (asset, document) = view::selected_document(state)?;
    Ok(TweenPreviewAsset {
        asset_id: asset.id.clone(),
        revision: view::revision(asset, &document),
        clip: document.clip()?,
        targets: targets(&document)?,
        keys: motion_keys(&document),
    })
}

/// The vector clips of `document`, each as the key its `to` value makes. A
/// clip with an effect has no end value of its own, so it makes none.
fn motion_keys(document: &TweenDocument) -> Vec<MotionKey> {
    let nodes = document.nodes();
    nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node["kind"] == 0 && node.get("effect").is_none_or(serde_json::Value::is_null))
        .filter_map(|(index, node)| {
            let target = &node["target"];
            let name = target.get("source").unwrap_or(target)["name"].as_str()?;
            let value = match serde_json::from_value::<Value>(node["to"].clone()).ok()? {
                Value::Vec2(value) => value.to_array().to_vec(),
                Value::Vec3(value) => value.to_array().to_vec(),
                _ => return None,
            };
            let parent = usize::try_from(node["parent"].as_i64()?).ok()?;
            Some(MotionKey {
                binding: name.to_owned(),
                track: label(parent, nodes.get(parent)?),
                clip: label(index, node),
                node: index,
                value,
            })
        })
        .collect()
}

fn targets(document: &TweenDocument) -> Result<BTreeMap<String, ValueShape>, EditorProjectError> {
    let mut targets = BTreeMap::new();
    for node in document.nodes().iter().filter(|node| node["kind"] == 0) {
        let target = &node["target"];
        let source = target.get("source").unwrap_or(target);
        let kind = if let Some(source_shape) = target.get("source_shape") {
            serde_json::from_value::<ValueShape>(source_shape.clone()).expect("validated source shape")
        } else {
            serde_json::from_value::<Value>(node["to"].clone())
                .expect("validated value")
                .shape()
        };
        let name = source["name"].as_str().expect("serializable target");
        if targets.insert(name.to_string(), kind).is_some_and(|old| old != kind) {
            return Err(invalid(format!(
                "Binding '{name}' is used with incompatible value types"
            )));
        }
    }
    Ok(targets)
}

#[cfg(test)]
#[path = "../tests/project/preview.rs"]
mod tests;
