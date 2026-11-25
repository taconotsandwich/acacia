//! The tween asset kind: its inspector rows and its field edits.

use acacia_editor::package::{ASSET_KINDS, AssetKindClaim, AssetKindProvider};

use super::{inspector_fields, set_inspector_field};

#[linkme::distributed_slice(ASSET_KINDS)]
static TWEEN_ASSETS: AssetKindProvider = AssetKindProvider {
    package: "acacia-tweening",
    claim: AssetKindClaim::FieldKey("tween:"),
    inspector_fields,
    set_field: set_inspector_field,
};
