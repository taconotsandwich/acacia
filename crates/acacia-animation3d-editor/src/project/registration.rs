//! The animation clip asset kinds: their inspector rows. Clip fields are
//! edited through the Animation panel, so the kind claims no field edits.

use acacia_editor::package::{AssetKindClaim, AssetKindProvider};

use super::animation::animation_clip_inspector_fields;

const ANIMATION_CLIP_ASSETS: AssetKindProvider = AssetKindProvider {
    package: "acacia-animation3d",
    claim: AssetKindClaim::Nothing,
    inspector_fields: |project_dir, registry_path, _registry_kind| {
        animation_clip_inspector_fields(project_dir, registry_path)
    },
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(ANIMATION_CLIP_ASSETS);
}
