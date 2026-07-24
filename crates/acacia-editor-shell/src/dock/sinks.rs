//! Snapshot-to-Slint sink layer.
//!
//! Converts the editor's read-only [`EditorPanelSnapshot`] into the row structs
//! generated from `ui/` and pushes them into the [`EditorBridge`] global, from
//! which every panel — wherever it is docked — reads its data. [`sync_all`]
//! refreshes everything; [`sync_hints`] refreshes only the groups a command
//! touched, mapping each [`EditorRefreshHint`] to its setters.
//!
//! Sinks only read the snapshot and write bridge properties. They never borrow
//! the editor host or mutate the dock tree, so they are reentrancy-safe against
//! the `run_command` / dock-mutation borrow patterns in `main.rs`.

#[path = "sinks/activity.rs"]
mod activity;
#[path = "sinks/asset_inspector.rs"]
mod asset_inspector;
#[path = "sinks/asset_structure.rs"]
mod asset_structure;
#[path = "sinks/assets.rs"]
mod assets;
#[path = "sinks/hierarchy.rs"]
mod hierarchy;
#[path = "sinks/inspector.rs"]
mod inspector;
#[path = "sinks/options.rs"]
mod options;
#[path = "sinks/preview.rs"]
mod preview;
#[path = "sinks/profiler.rs"]
mod profiler;
#[path = "sinks/status.rs"]
mod status;
#[path = "sinks/target.rs"]
mod target;
#[path = "sinks/timeline.rs"]
mod timeline;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "sinks/ui_document.rs"]
mod ui_document;

#[cfg(test)]
use std::collections::HashMap;
use std::collections::HashSet;
#[cfg(test)]
use std::rc::Rc;

#[cfg(test)]
use acacia_api_desc::{ComponentCategory, ComponentDescriptor};
#[cfg(test)]
use acacia_editor::asset_tree::FolderNode;
use acacia_editor::session::EditorRefreshHint;
#[cfg(test)]
use acacia_editor::session::{EditorJobStatus, ScriptChangePolicy, ScriptReloadState};
#[cfg(test)]
use acacia_editor::state::ConsoleEntry;
use acacia_editor::state::EditorPanelSnapshot;
#[cfg(test)]
use acacia_editor::state::ScriptBehaviorEntry;
#[cfg(test)]
use acacia_editor::state::{AssetEntry, InspectorSection, Node};
#[cfg(test)]
use acacia_profiler::{FrameDetail, FrameSummary};
#[cfg(test)]
use slint::Color;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

#[cfg(test)]
use crate::dock::projection::replace_model_rows;
use crate::thumbnails::ThumbnailCache;
#[cfg(test)]
use crate::InspectorRow;
use crate::{EditorBridge, FloatingPanelWindow, MainWindow};

#[cfg(test)]
use activity::{
    debugger_rows, log_row, task_rows, task_status_label, visible_log_entries, LogOptions,
};
use activity::{set_debugger, set_log, set_tasks};
#[cfg(test)]
use asset_inspector::{css_asset_inspector_rows, node_asset_inspector_rows};
use asset_structure::set_asset_structure;
#[cfg(test)]
use asset_structure::{
    flatten_css_structure, flatten_ui_structure, read_css_asset_source, read_node_asset_nodes,
    selected_asset, selected_node_asset_row,
};
#[cfg(test)]
pub(crate) use assets::asset_kind_icon;
#[cfg(test)]
use assets::{
    asset_data_type_label, asset_icon, asset_row, child_folder_nodes, filtered_assets_in_folder,
    folder_row,
};
use assets::{
    asset_folder_tree_rows, asset_state_label, reference_asset_matches, search_asset_leaf_row,
    set_asset_browser_folder, set_asset_child_folders, set_assets, set_folders,
};
use hierarchy::{child_indices_sorted, root_indices_sorted, set_world_hierarchy};
#[cfg(test)]
use hierarchy::{flatten_hierarchy, hierarchy_issue_summaries, node_kind_icon_token};
#[cfg(any(test, feature = "editor-package-acacia-ui"))]
use inspector::parse_swatch_color;
use inspector::InspectorOptions;
use inspector::{blank_inspector_row, inspector_row, section_header_row, set_inspector};
#[cfg(test)]
use inspector::{inspector_section_rows, inspector_section_rows_for_mode};
#[cfg(test)]
use options::{
    component_options, component_picker_message, component_picker_needs_build,
    filter_assets_by_kind, reference_options,
};
#[cfg(test)]
use preview::asset_has_preview;
#[cfg(all(test, feature = "editor-package-acacia-ui"))]
use preview::css_source_preview;
#[cfg(test)]
use preview::world_viewport_context;
use preview::{set_asset_preview_context, set_viewport_context};
pub use profiler::sync_profiler;
#[cfg(test)]
use profiler::{
    frame_summary_rows, gpu_pass_rows, phase_rows, profiler_status, span_rows, system_rows,
};
#[cfg(test)]
use status::selected_asset_fields;
use status::{
    set_asset_selection, set_data_asset_types, set_history, set_project, set_selection,
    set_viewport_status,
};
#[cfg(test)]
use timeline::{animation_rows, animation_selected_key, animation_selected_key_index};
use timeline::{set_animation, set_timeline};
#[cfg(all(test, feature = "editor-package-acacia-ui"))]
use ui_document::{
    css_swatch_color, read_ui_document_outline, ui_document_error_row, ui_document_inspector_rows,
    ui_document_prepare_authoring_row, ui_document_target_asset,
};

pub trait BridgeSurface: ComponentHandle {
    fn editor_bridge(&self) -> EditorBridge<'_>;
}

impl BridgeSurface for MainWindow {
    fn editor_bridge(&self) -> EditorBridge<'_> {
        self.global::<EditorBridge>()
    }
}

impl BridgeSurface for FloatingPanelWindow {
    fn editor_bridge(&self) -> EditorBridge<'_> {
        self.global::<EditorBridge>()
    }
}

/// Build every panel model and scalar property from the snapshot. Called at
/// startup and after any command whose effects are broad. The `thumbs` cache is
/// consulted while building the asset grid; it lives on the UI thread because it
/// holds non-`Send` `slint::Image`s.
pub fn sync_all(
    window: &impl BridgeSurface,
    snapshot: &EditorPanelSnapshot,
    thumbs: &ThumbnailCache,
) {
    let bridge = window.editor_bridge();
    set_world_hierarchy(&bridge, snapshot);
    set_asset_structure(&bridge, snapshot);
    set_inspector(&bridge, snapshot);
    set_folders(&bridge, snapshot);
    set_asset_child_folders(&bridge, snapshot);
    set_assets(&bridge, snapshot, thumbs);
    set_asset_browser_folder(&bridge, snapshot);
    set_log(&bridge, snapshot);
    set_debugger(&bridge, snapshot);
    set_tasks(&bridge, snapshot);
    set_timeline(&bridge, snapshot);
    set_animation(&bridge, snapshot);
    set_project(&bridge, snapshot);
    set_history(&bridge, snapshot);
    set_viewport_status(&bridge, snapshot);
    set_viewport_context(&bridge, snapshot);
    set_asset_preview_context(&bridge, snapshot);
    set_selection(&bridge, snapshot);
    set_asset_selection(&bridge, snapshot);
}

/// Refresh only the panel groups implied by `hints`, reusing the same setters as
/// [`sync_all`]. Called after a command dispatches.
pub fn sync_hints(
    window: &impl BridgeSurface,
    snapshot: &EditorPanelSnapshot,
    hints: &[EditorRefreshHint],
    thumbs: &ThumbnailCache,
) {
    let bridge = window.editor_bridge();
    for hint in hints {
        match hint {
            EditorRefreshHint::World => {
                set_world_hierarchy(&bridge, snapshot);
                set_asset_structure(&bridge, snapshot);
                set_history(&bridge, snapshot);
                set_viewport_status(&bridge, snapshot);
                set_asset_preview_context(&bridge, snapshot);
                set_selection(&bridge, snapshot);
            }
            EditorRefreshHint::History => {
                set_world_hierarchy(&bridge, snapshot);
                set_asset_structure(&bridge, snapshot);
                set_history(&bridge, snapshot);
                set_selection(&bridge, snapshot);
            }
            EditorRefreshHint::Inspector => {
                set_asset_structure(&bridge, snapshot);
                set_inspector(&bridge, snapshot);
                set_viewport_status(&bridge, snapshot);
                set_asset_preview_context(&bridge, snapshot);
                set_selection(&bridge, snapshot);
                // The inspector header's path subtitle reads `selected-asset-path`,
                // published by `set_asset_selection`. An Inspector hint fires whenever
                // the inspector target changes (select, and undo/redo of a selection),
                // so the asset-path subtitle must refresh in the same pass — otherwise
                // undoing back to an asset target leaves the header one refresh stale.
                set_asset_selection(&bridge, snapshot);
                // The Timeline panel binds against the selected asset, so a changed
                // inspector target (select, undo/redo of selection) re-derives it.
                set_timeline(&bridge, snapshot);
                set_animation(&bridge, snapshot);
            }
            EditorRefreshHint::Assets => {
                set_asset_structure(&bridge, snapshot);
                set_inspector(&bridge, snapshot);
                set_folders(&bridge, snapshot);
                set_asset_child_folders(&bridge, snapshot);
                set_assets(&bridge, snapshot, thumbs);
                set_asset_browser_folder(&bridge, snapshot);
                set_asset_selection(&bridge, snapshot);
                set_asset_preview_context(&bridge, snapshot);
                // A script build refreshes the asset registry under an Assets hint;
                // re-sync the data-asset type list so freshly harvested types reach
                // the "New Data Asset" menu.
                set_data_asset_types(&bridge, snapshot);
                // A timeline edit (e.g. duration) reimports the asset under an
                // Assets hint; refresh the panel so it reflects the new document.
                set_timeline(&bridge, snapshot);
                set_animation(&bridge, snapshot);
            }
            EditorRefreshHint::Console => {
                set_log(&bridge, snapshot);
                set_debugger(&bridge, snapshot);
            }
            EditorRefreshHint::Project => {
                set_project(&bridge, snapshot);
                set_debugger(&bridge, snapshot);
                set_history(&bridge, snapshot);
            }
            EditorRefreshHint::Jobs => {
                set_tasks(&bridge, snapshot);
                set_debugger(&bridge, snapshot);
            }
        }
    }
    set_viewport_context(&bridge, snapshot);
    set_asset_preview_context(&bridge, snapshot);
}

/// Rebuild only the hierarchy rows from the bridge's current view-state. Used by
/// the view-state callbacks (expand/collapse, filter, selection-set edits) that
/// change nothing in the editor model but still need the rows recomputed.
pub fn sync_hierarchies(window: &impl BridgeSurface, snapshot: &EditorPanelSnapshot) {
    let bridge = window.editor_bridge();
    set_world_hierarchy(&bridge, snapshot);
    set_asset_structure(&bridge, snapshot);
    set_viewport_context(&bridge, snapshot);
    set_asset_preview_context(&bridge, snapshot);
}

pub fn sync_inspector(window: &impl BridgeSurface, snapshot: &EditorPanelSnapshot) {
    let bridge = window.editor_bridge();
    set_inspector(&bridge, snapshot);
}

pub fn sync_console(window: &impl BridgeSurface, snapshot: &EditorPanelSnapshot) {
    let bridge = window.editor_bridge();
    set_log(&bridge, snapshot);
    set_debugger(&bridge, snapshot);
}

/// Collect a Slint `[string]` model into a set of owned ids.
fn id_set(model: &ModelRc<SharedString>) -> HashSet<String> {
    model.iter().map(|value| value.to_string()).collect()
}

fn vec_model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

// --- Profiler panel ---------------------------------------------------------
//
// Unlike the panels above, the profiler is NOT snapshot-driven: its data is live
// engine telemetry read from the viewport renderer each tick (see `main.rs`), so
// it has no `EditorRefreshHint` and is not wired into `sync_all`/`sync_hints`.

/// One-frame budget at 60 fps; frames above this color their bar red.
#[cfg(test)]
#[path = "sinks/tests/mod.rs"]
mod tests;
