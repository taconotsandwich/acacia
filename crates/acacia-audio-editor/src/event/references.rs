//! What an event starts when it plays, whether that ever comes back to it, and
//! whether it takes what the event sets on it. The runtime refuses such a start
//! only when it happens; saving refuses it first, with the runtime's own rules.

use acacia_audio::AudioEventDefinition;

use crate::document::host::{self, AssetInfo};
use crate::document::{Diagnostic, checked_path, document_check, parse_document};

use super::EVENT_DATA_TYPE;

document_check!(EVENT_DATA_TYPE, check_nesting);
document_check!(EVENT_DATA_TYPE, check_child_overrides);

/// What the event nests, by the definition's own rule, which import holds it
/// to as well.
fn check_nesting(text: &str) -> Vec<Diagnostic> {
    // A document that does not read is the general check's to report.
    let Ok(event) = parse_document::<AudioEventDefinition>(text) else {
        return Vec::new();
    };
    event
        .validate_nesting(&checked_path(), load_event)
        .err()
        .map(|error| Diagnostic::error(None, error.to_string()))
        .into_iter()
        .collect()
}

/// The overrides the event sets on the events it starts, by the definition's
/// own check, which import holds it to as well.
fn check_child_overrides(text: &str) -> Vec<Diagnostic> {
    let Ok(event) = parse_document::<AudioEventDefinition>(text) else {
        return Vec::new();
    };
    event
        .validate_child_overrides(|reference| load_event(reference).map(|(_, event)| event))
        .err()
        .map(|error| Diagnostic::error(None, error.to_string()))
        .into_iter()
        .collect()
}

/// The asset a reference names, in the forms the importer resolves. A package
/// or builtin key names nothing in the project.
pub(crate) fn referenced_asset(reference: &str) -> Result<Option<AssetInfo>, String> {
    if reference.starts_with("pkg://") || reference.starts_with("builtin://") {
        return Ok(None);
    }
    match reference.strip_prefix("project://") {
        Some(key) => host::asset_at_path(key.split('#').next().unwrap_or(key)),
        None => host::asset(reference),
    }
}

/// The event document a reference names, with the path that identifies it
/// whichever way it is referred to. Anything else starts nothing further.
fn load_event(reference: &str) -> Option<(String, AudioEventDefinition)> {
    let asset = referenced_asset(reference).ok()??;
    if !asset.path.ends_with(".acaciadata") {
        return None;
    }
    let bytes = host::read_bytes(&asset.id).ok()?;
    let event = parse_document(std::str::from_utf8(&bytes).ok()?).ok()?;
    Some((asset.path, event))
}

/// Whether a reference names an asset of the project that is no event. One that
/// names nothing is the reference checks' to report.
pub(crate) fn names_other_than_event(reference: &str) -> bool {
    matches!(referenced_asset(reference), Ok(Some(_))) && load_event(reference).is_none()
}
