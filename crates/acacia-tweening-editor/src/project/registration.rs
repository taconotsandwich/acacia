//! The tween asset kind: its inspector rows and its field edits.

use acacia_editor::package::{AssetKindClaim, AssetKindProvider};

use super::{inspector_fields, set_inspector_field};

const TWEEN_ASSETS: AssetKindProvider = AssetKindProvider {
    package: "acacia-tweening",
    claim: AssetKindClaim::FieldKey("tween:", set_inspector_field),
    inspector_fields: |project_dir, registry_path, _registry_kind| {
        inspector_fields(project_dir, registry_path)
    },
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TWEEN_ASSETS);
}
