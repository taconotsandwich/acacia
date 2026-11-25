//! The timeline asset kind: its inspector rows and its field edits.

use crate::package::{ASSET_KINDS, AssetKindProvider};

use super::super::is_timeline_type;
use super::{set_project_timeline_field_journaled, timeline_inspector_fields};

#[linkme::distributed_slice(ASSET_KINDS)]
static TIMELINE_ASSETS: AssetKindProvider = AssetKindProvider {
    package: "acacia-timeline",
    claims: is_timeline_type,
    inspector_fields: timeline_inspector_fields,
    set_field: set_project_timeline_field_journaled,
};
