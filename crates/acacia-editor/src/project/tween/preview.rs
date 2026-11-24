use std::collections::BTreeMap;

use acacia_tween::{TweenClip, TweenValueKind};

use super::{EditorProjectError, TweenDocument, invalid, view};
use crate::state::EditorState;

pub(crate) struct TweenPreviewAsset {
    pub asset_id: String,
    pub revision: String,
    pub clip: TweenClip,
    pub targets: BTreeMap<String, TweenValueKind>,
}

pub(crate) fn selected_tween_preview_asset(
    state: &EditorState,
) -> Result<TweenPreviewAsset, EditorProjectError> {
    let (asset, document) = view::selected_document(state)?;
    Ok(TweenPreviewAsset {
        asset_id: asset.id.clone(),
        revision: view::revision(asset, &document),
        clip: document.clip()?,
        targets: targets(&document)?,
    })
}

fn targets(
    document: &TweenDocument,
) -> Result<BTreeMap<String, TweenValueKind>, EditorProjectError> {
    let mut targets = BTreeMap::new();
    for node in document.nodes().iter().filter(|node| node["kind"] == 0) {
        let target = &node["target"];
        let source = target.get("source").unwrap_or(target);
        let kind = target.get("source_kind").unwrap_or(&node["value_kind"]);
        let kind = match kind.as_u64().expect("validated kind") {
            0 => TweenValueKind::Scalar,
            1 => TweenValueKind::Vector2,
            2 => TweenValueKind::Vector3,
            3 => TweenValueKind::Vector4,
            4 => TweenValueKind::Quaternion,
            5 => TweenValueKind::Color,
            _ => unreachable!("validated kind"),
        };
        let name = source["name"].as_str().expect("serializable target");
        if targets
            .insert(name.to_string(), kind)
            .is_some_and(|old| old != kind)
        {
            return Err(invalid(format!(
                "Binding '{name}' is used with incompatible value types"
            )));
        }
    }
    Ok(targets)
}

#[cfg(test)]
#[path = "../../tests/project/tween/preview.rs"]
mod tests;
