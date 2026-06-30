use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::play::PlayModeBackend;
use acacia_editor::service::{EditorCommandResult, EditorCommandStatus, EditorService};
use acacia_editor::state::ConsoleEntry;
use acacia_editor_runtime::RuntimePlayBackend;

use crate::MainWindow;

use super::{apply_refresh, push_console_entry_synced};

/// The single read-after-write path for every editor action. Borrows the host
/// mutably, runs the command against the service, captures its refresh hints,
/// then reads a fresh snapshot -- all while holding the borrow. The borrow is
/// dropped before `sync_hints` so the panel sync (and any re-entrant UI work it
/// triggers) never observes the `RefCell` as already-borrowed.
pub(super) fn run_command(
    host: &Rc<RefCell<EditorHost>>,
    window: &MainWindow,
    f: impl FnOnce(&mut EditorService) -> EditorCommandResult,
) -> EditorCommandResult {
    let result = {
        let mut host = host.borrow_mut();
        f(host.service_mut())
    };
    // Borrow released above; `apply_refresh` re-borrows to snapshot + repaint.
    apply_refresh(window, host, &result.refresh_hints);
    result
}

/// When a project-settings edit lands while a play session is active, drop a
/// console hint that the change applies on the *next* play start, not the running
/// session. Editor play sessions hydrate authored settings at play start (see
/// `RuntimePlayBackend::enter`), so a live edit does not retroactively re-publish
/// layer names / collision matrices into the world that is already running; the
/// honest, v1-simple surface is a hint, not live hot-apply plumbing. No-op when
/// the edit failed/was a no-op, or when nothing is playing.
pub(super) fn note_settings_apply_on_next_play(
    service: &mut EditorService,
    result: &EditorCommandResult,
    playing: bool,
) {
    if playing && result.is_success() {
        service.push_console_entry(ConsoleEntry::info(
            "Settings change applies on next play.",
            "settings",
        ));
    }
}

pub(super) fn apply_live_node_edit(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    node_id: &str,
    result: &EditorCommandResult,
) {
    if !result.is_success() || !play_backend.borrow().is_active() {
        return;
    }
    let node = match host.borrow().service().node_data_for_live_edit(node_id) {
        Ok(node) => node,
        Err(err) => {
            push_console_entry_synced(
                window,
                host,
                ConsoleEntry::warn(format!("Live edit skipped: {err}"), "play"),
            );
            return;
        }
    };
    if let Err(err) = play_backend.borrow_mut().apply_node(&node) {
        push_console_entry_synced(
            window,
            host,
            ConsoleEntry::warn(format!("Live edit skipped: {err}"), "play"),
        );
    }
}

/// After a "Create" command lands a new asset, scope the browser to its fixed
/// `folder` (prefix-less stored form) and select it by `asset_id`, folding the
/// follow-up commands' refresh hints into `base` so the single `run_command`
/// sync repaints everything at once. The new asset becomes visible and selected
/// so the selection-strip rename field is ready for inline rename. A no-op when
/// the create failed or no id resolved.
pub(super) fn reveal_created_asset(
    service: &mut EditorService,
    mut base: EditorCommandResult,
    folder: &str,
    asset_id: &str,
) -> EditorCommandResult {
    if base.status == EditorCommandStatus::Failed {
        return base;
    }
    merge_command_hints(&mut base, service.set_asset_browser_folder(folder));
    if !asset_id.is_empty() {
        merge_command_hints(&mut base, service.select_asset(asset_id));
    }
    base
}

/// Append `source`'s refresh hints onto `target`, skipping duplicates. Lets a
/// wire chain several service calls under one `run_command` and still sync each
/// touched surface exactly once.
pub(super) fn merge_command_hints(target: &mut EditorCommandResult, source: EditorCommandResult) {
    for hint in source.refresh_hints {
        if !target.refresh_hints.contains(&hint) {
            target.refresh_hints.push(hint);
        }
    }
}

/// Resolve the registered asset id for a project-relative `path` in the freshly
/// refreshed snapshot. Used by the clip / UI-document / script create wires,
/// whose service methods return the new path rather than the id.
pub(super) fn asset_id_for_path(service: &EditorService, path: &str) -> String {
    service
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == path)
        .map(|asset| asset.id)
        .unwrap_or_default()
}

/// Split a comma-separated labels string into individual labels: trim each entry
/// and drop the empties so trailing commas or stray whitespace never produce a
/// blank label. The service normalizes (dedupes/sorts) on its side.
pub(super) fn parse_labels(input: &str) -> Vec<String> {
    input
        .split(',')
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .map(str::to_string)
        .collect()
}
