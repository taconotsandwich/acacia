use std::collections::BTreeSet;
use std::path::Path;

use acacia_editor::session::EditorSession;
use acacia_project::ignore::ProjectIgnore;

use super::events::{EventState, is_ignored_path};
use super::pending::import_path_matches;

pub(super) fn scan_project(
    session: &mut EditorSession,
    project_dir: &Path,
    watch_root: &Path,
    ignore: &ProjectIgnore,
    known: &BTreeSet<String>,
) -> Result<Vec<(String, EventState)>, String> {
    // The project refresh treats an absent assets root as an empty registry
    // scan. Keep recovery pending until the root is readable again instead.
    std::fs::read_dir(watch_root).map_err(|error| error.to_string())?;
    let mut paths = known.clone();
    let mut remember_sources = |session: &EditorSession| {
        paths.extend(
            session
                .assets()
                .iter()
                .map(|asset| asset.path.split('#').next().unwrap_or_default().to_string()),
        );
    };
    remember_sources(session);
    let result = session.rescan_assets();
    if !result.is_success() {
        return Err(result.message);
    }
    remember_sources(session);
    reconcile_paths(project_dir, ignore, paths)
}

pub(super) fn record_known_path(known: &mut BTreeSet<String>, path: &str, state: EventState) {
    match state {
        EventState::Present => {
            known.insert(path.to_string());
        }
        EventState::Removed => known.retain(|known| !import_path_matches(known, path)),
    }
}

fn reconcile_paths(
    project_dir: &Path,
    ignore: &ProjectIgnore,
    paths: BTreeSet<String>,
) -> Result<Vec<(String, EventState)>, String> {
    let mut changes = Vec::new();
    for path in paths {
        if !path.starts_with("assets/") || is_ignored_path(&path) {
            continue;
        }
        if ignore.is_ignored_relative(&path, false) {
            changes.push((path, EventState::Removed));
            continue;
        }
        let state = match std::fs::metadata(project_dir.join(&path)) {
            Ok(metadata) if metadata.is_file() => EventState::Present,
            Ok(metadata) if metadata.is_dir() => continue,
            Ok(_) => EventState::Removed,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => EventState::Removed,
            Err(error) => return Err(format!("{path}: {error}")),
        };
        changes.push((path, state));
    }
    Ok(changes)
}

#[cfg(test)]
#[path = "../tests/import_watcher/reconciliation/mod.rs"]
mod tests;
