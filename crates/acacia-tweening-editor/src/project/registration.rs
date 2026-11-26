//! The tween asset kind: its inspector rows and its field edits.

use acacia_editor::package::{ASSET_KINDS, AssetKindClaim, AssetKindProvider};

use super::{inspector_fields, set_inspector_field};

#[linkme::distributed_slice(ASSET_KINDS)]
static TWEEN_ASSETS: AssetKindProvider = AssetKindProvider {
    package: "acacia-tweening",
    claim: AssetKindClaim::FieldKey("tween:", set_inspector_field),
    inspector_fields: |project_dir, registry_path, _registry_kind| {
        inspector_fields(project_dir, registry_path)
    },
};
