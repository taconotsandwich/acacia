use std::collections::BTreeMap;

use acacia_editor::state::EditorState;
use acacia_tween::TweenClip;
use acacia_value::{Value, ValueShape};

use super::{EditorProjectError, TweenDocument, invalid, view};

pub(crate) struct TweenPreviewAsset {
    pub asset_id: String,
    pub revision: String,
    pub clip: TweenClip,
    pub targets: BTreeMap<String, ValueShape>,
}

pub(crate) fn selected_tween_preview_asset(state: &EditorState) -> Result<TweenPreviewAsset, EditorProjectError> {
    let (asset, document) = view::selected_document(state)?;
    Ok(TweenPreviewAsset {
        asset_id: asset.id.clone(),
        revision: view::revision(asset, &document),
        clip: document.clip()?,
        targets: targets(&document)?,
    })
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
