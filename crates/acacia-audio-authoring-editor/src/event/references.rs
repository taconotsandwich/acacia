//! What an event starts when it plays, whether that ever comes back to it,
//! whether it takes what the event sets on it, and whether what a stinger or a
//! dialogue line names is an event at all. The runtime refuses such a start
//! only when it happens; saving refuses it first, with the runtime's own rules.

use acacia_audio::AudioEventDefinition;

use acacia_audio_session_editor::document::host::{self, AssetInfo};
use acacia_audio_session_editor::document::{
    Diagnostic, DocumentCheck, DocumentSession, checked_path, parse_document,
};

use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;

const NESTING_CHECK: DocumentCheck = DocumentCheck {
    data_type: EVENT_DATA_TYPE,
    check: check_nesting,
};

const CHILD_OVERRIDES_CHECK: DocumentCheck = DocumentCheck {
    data_type: EVENT_DATA_TYPE,
    check: check_child_overrides,
};

const EVENT_TARGETS_CHECK: DocumentCheck = DocumentCheck {
    data_type: EVENT_DATA_TYPE,
    check: check_event_targets,
};

pub(crate) fn register_document_checks(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(NESTING_CHECK);
    registry.add(CHILD_OVERRIDES_CHECK);
    registry.add(EVENT_TARGETS_CHECK);
}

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

fn check_event_targets(text: &str) -> Vec<Diagnostic> {
    let Ok(event) = parse_document::<AudioEventDefinition>(text) else {
        return Vec::new();
    };
    target_problem(&event)
        .map(|problem| Diagnostic::error(None, problem))
        .into_iter()
        .collect()
}

/// Why the engine would stop on a stinger or dialogue line of `event`, by the
/// definition's own rule, which import holds it to as well.
pub(crate) fn target_problem(event: &AudioEventDefinition) -> Option<String> {
    event
        .validate_event_targets(is_event)
        .err()
        .map(|error| error.to_string())
}

/// Whether the asset a reference names is an event. One that names nothing,
/// or cannot be checked, is the reference checks' to report.
fn is_event(reference: &str) -> Option<bool> {
    let asset = referenced_asset(reference).ok()??;
    Some(
        DocumentSession::open_asset(&asset.id, &asset.path).is_ok_and(|document| {
            document.data_type() == EVENT_DATA_TYPE
                && document.read::<AudioEventDefinition>().is_ok()
        }),
    )
}
