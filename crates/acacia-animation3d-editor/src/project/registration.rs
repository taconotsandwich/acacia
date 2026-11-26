//! The animation clip asset kinds: their inspector rows. Clip fields are
//! edited through the Animation panel, so the kind claims no field edits.

use acacia_editor::package::{ASSET_KINDS, AssetKindClaim, AssetKindProvider};

use super::animation::animation_clip_inspector_fields;

#[linkme::distributed_slice(ASSET_KINDS)]
static ANIMATION_CLIP_ASSETS: AssetKindProvider = AssetKindProvider {
    package: "acacia-animation3d",
    claim: AssetKindClaim::Nothing,
    inspector_fields: |project_dir, registry_path, _registry_kind| {
        animation_clip_inspector_fields(project_dir, registry_path)
    },
};
