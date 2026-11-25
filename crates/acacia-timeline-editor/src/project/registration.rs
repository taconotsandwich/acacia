//! The timeline asset kind: its inspector rows and its field edits.

use acacia_editor::package::{ASSET_KINDS, AssetKindClaim, AssetKindProvider};
use acacia_editor::project::is_timeline_type;

use super::{set_project_timeline_field_journaled, timeline_inspector_fields};

#[linkme::distributed_slice(ASSET_KINDS)]
static TIMELINE_ASSETS: AssetKindProvider = AssetKindProvider {
    package: "acacia-timeline",
    claim: AssetKindClaim::TypeHeader(is_timeline_type),
    inspector_fields: timeline_inspector_fields,
    set_field: set_project_timeline_field_journaled,
};
