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
mod tests {
    use super::*;
    use acacia_tween::{TweenAxis, TweenTarget};
    use glam::Vec3;

    #[test]
    fn preview_bindings_use_source_type_for_axes_and_deduplicate_names() {
        let vector = TweenTarget::<Vec3>::named("position").unwrap();
        let clip = TweenClip::to(
            TweenTarget::<f32>::axis(vector.clone(), TweenAxis::X).unwrap(),
            1.,
            1.,
            Default::default(),
        )
        .unwrap()
        .append(TweenClip::to(vector, Vec3::ZERO, 1., Default::default()).unwrap())
        .unwrap();
        let doc = TweenDocument::read(&clip.serialize().unwrap()).unwrap();
        assert_eq!(
            targets(&doc).unwrap(),
            BTreeMap::from([("position".into(), TweenValueKind::Vector3)])
        );
        let invalid = clip
            .append(
                TweenClip::to(
                    TweenTarget::<f32>::named("position").unwrap(),
                    1.,
                    1.,
                    Default::default(),
                )
                .unwrap(),
            )
            .unwrap();
        assert!(targets(&TweenDocument::read(&invalid.serialize().unwrap()).unwrap()).is_err());
    }
}
