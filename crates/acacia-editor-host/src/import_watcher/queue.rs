use std::collections::{BTreeSet, HashSet};

use super::events::{classify_event, direct_event_targets, EventClass, EventState};
use super::pending::{import_path_matches, HeldImportRetries, PendingImports};
use super::ImportFlight;

pub(super) fn apply_direct_import_event(
    pending_imports: &mut PendingImports,
    held_retries: &mut HeldImportRetries,
    in_flight: &mut Option<ImportFlight>,
    direct_targets: &mut BTreeSet<String>,
    path: &str,
    state: EventState,
    importable_exts: &HashSet<String>,
) {
    match state {
        EventState::Present => {
            held_retries.mark_available(path);
            if let Some(flight) = in_flight {
                flight.mark_available(path);
            }
            direct_targets.extend(direct_event_targets(
                path,
                EventState::Present,
                importable_exts,
            ));
        }
        EventState::Removed => {
            pending_imports.forget(path);
            held_retries.mark_unavailable(path);
            if let Some(flight) = in_flight {
                flight.mark_unavailable(path);
            }
            direct_targets.retain(|target| !import_path_matches(target, path));
        }
    }
}

pub(super) fn retain_importable_queued_paths(
    pending_imports: &mut PendingImports,
    held_retries: &mut HeldImportRetries,
    importable_exts: &HashSet<String>,
) {
    pending_imports
        .retain(|path| matches!(classify_event(path, importable_exts), EventClass::Import(_)));
    held_retries
        .retain(|path| matches!(classify_event(path, importable_exts), EventClass::Import(_)));
}

pub(super) fn note_importable_target(
    pending_imports: &mut PendingImports,
    path: &str,
    importable_exts: &HashSet<String>,
) -> bool {
    if !matches!(classify_event(path, importable_exts), EventClass::Import(_)) {
        return false;
    }
    pending_imports.note(path.to_string());
    true
}
