use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorRefreshHint;
use acacia_editor::state::DropPosition;
use acacia_editor_runtime::RuntimePlayBackend;
use slint::{ComponentHandle, Model, SharedString};

use crate::managed_editor::ManagedEditorDeclarations;
use crate::{EditorBridge, MainWindow};

use super::command_helpers::{
    apply_live_node_edit, asset_id_for_path, reveal_created_asset, run_command,
};
use super::console::push_console_error;
use super::model_helpers::{id_vec, string_model};
use super::project_paths::{node_asset_stem, unique_asset_stem};
use super::selection_helpers::{active_after_selection, compute_selection, effective_selection};
use super::surface_sync::{
    sync_hierarchies_surfaces, sync_hints_surfaces, sync_inspector_surfaces,
};
#[cfg(feature = "editor-package-acacia-ui")]
use super::viewport_preview::is_ui_document_preview_asset;
use super::viewport_surfaces::{
    is_known_viewport_context_kind, set_viewport_context_kind_surfaces,
};
use super::{
    request_viewport_frames, VIEWPORT_SETTLE_FRAME_REQUESTS, VIEWPORT_SINGLE_FRAME_REQUEST,
};

pub(super) fn wire_world_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    managed_editor: &Rc<ManagedEditorDeclarations>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
    asset_preview_frame_requests: &Rc<RefCell<u8>>,
) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_run_managed_command({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |command_id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let command_id = command_id.to_string();
            if let Err(err) = crate::managed_editor::execute_command(command_id.as_str()) {
                push_console_error(
                    &window,
                    &host,
                    format!("managed command '{command_id}' failed: {err}"),
                    "managed editor",
                );
            }
        }
    });

    bridge.on_set_viewport_context({
        let host = Rc::clone(host);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let weak = window.as_weak();
        move |kind| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let kind = kind.to_string();
            if !is_known_viewport_context_kind(kind.as_str()) {
                return;
            }
            set_viewport_context_kind_surfaces(&window, kind.as_str());
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchies_surfaces(&window, &snapshot);
            request_viewport_frames(&viewport_frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        }
    });

    bridge.on_select_node({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            set_viewport_context_kind_surfaces(&window, "world");
            let id = id.to_string();
            run_command(&host, &window, move |service| service.select_node(&id));
        }
    });

    // Typed-node creation: resolve the preset key to its base name + component
    // set, then create the node pre-fitted with those components as one undoable
    // command. An unknown key is a no-op (the menu only ever sends keys from the
    // preset table, so this is just defense in depth).
    bridge.on_create_node_preset({
        let host = Rc::clone(host);
        let managed_editor = Rc::clone(managed_editor);
        let weak = window.as_weak();
        move |key| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let key = key.to_string();
            let Some(declaration) = managed_editor
                .node_creations
                .iter()
                .find(|declaration| declaration.id == key)
            else {
                push_console_error(
                    &window,
                    &host,
                    format!("Create node failed: managed declaration '{key}' is not loaded."),
                    "world nodes",
                );
                return;
            };
            let Some(dimension) = declaration.dimension_kind() else {
                push_console_error(
                    &window,
                    &host,
                    format!(
                        "Create node failed: managed declaration '{}' has unsupported dimension '{}'.",
                        declaration.id, declaration.dimension
                    ),
                    "world nodes",
                );
                return;
            };
            let base_name = declaration.display_name.clone();
            let component_names = declaration
                .components
                .iter()
                .map(|component| component.stable_id.clone())
                .collect::<Vec<_>>();
            run_command(&host, &window, move |service| {
                let components = component_names
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>();
                let (result, _) = service.create_node_with_preset(&base_name, &components, dimension);
                result
            });
        }
    });

    bridge.on_duplicate_node({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| service.duplicate_selected_node());
        }
    });

    // Snapshot the selected node's subtree into a reusable node asset under
    // `assets/node-assets/`, then reveal it in the browser so the user can rename
    // it inline. The default stem is the node's name normalized to a valid asset
    // stem and uniquified against the folder. A no-op when no node is selected
    // (the menu entry is also gated on a single selection).
    bridge.on_save_node_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let (node_id, assets, node_name) = {
                let snapshot = host.borrow().service().snapshot();
                (
                    snapshot.selected_node_id,
                    snapshot.assets,
                    snapshot.selected_node_name,
                )
            };
            if node_id.is_empty() {
                return;
            }
            let name = unique_asset_stem(&assets, "node-assets", &node_asset_stem(&node_name));
            run_command(&host, &window, move |service| {
                let (result, path) = service.create_node_asset(&node_id, &name);
                let asset_id = path
                    .map(|path| asset_id_for_path(service, &path))
                    .unwrap_or_default();
                reveal_created_asset(service, result, "node-assets", &asset_id)
            });
        }
    });

    bridge.on_apply_node_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let entity = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if entity.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.apply_node_asset_overrides(&entity)
            });
        }
    });

    bridge.on_unpack_node_instance({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let entity = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if entity.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.unpack_node_instance(&entity)
            });
        }
    });

    // Delete the whole multi-selection (or the active node when nothing extra is
    // selected) in one command, then clear the selection set.
    bridge.on_delete_node({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let active = host.borrow().service().snapshot().selected_node_id;
            let ids = effective_selection(&window, &active);
            if ids.is_empty() {
                return;
            }
            let result = run_command(&host, &window, move |service| {
                let refs = ids.iter().map(String::as_str).collect::<Vec<_>>();
                service.delete_nodes(&refs)
            });
            // Only drop the selection set when something was actually deleted (a
            // refused root-delete keeps the highlight), and rebuild the rows so the
            // cleared set is reflected immediately rather than on the next command.
            if result.is_success() {
                window
                    .global::<EditorBridge>()
                    .set_world_hierarchy_selected_ids(string_model(Vec::new()));
                let snapshot = host.borrow().service().snapshot();
                sync_hierarchies_surfaces(&window, &snapshot);
            }
        }
    });

    // Modifier-aware selection that maintains the multi-selection set alongside
    // the active node (which still drives the inspector). The set is written to
    // the bridge *before* the active-node command runs, so the hierarchy re-sync
    // that command triggers reads the updated set.
    bridge.on_select_node_at({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |id, additive, range| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            set_viewport_context_kind_surfaces(&window, "world");
            let id = id.to_string();
            let active = host.borrow().service().snapshot().selected_node_id;
            let visible = bridge
                .get_world_hierarchy_rows()
                .iter()
                .map(|row| row.id.to_string())
                .collect::<Vec<_>>();
            // Additive (Ctrl) extends the *live* selection, never a stale leftover
            // set from an unrelated command; Shift extends from the fixed anchor.
            let base = effective_selection(&window, &active);
            let anchor = bridge.get_world_hierarchy_anchor_id().to_string();
            let next = compute_selection(&id, additive, range, &anchor, &base, &visible);
            // Plain / Ctrl clicks reset the range anchor; Shift clicks keep it.
            if !range {
                bridge.set_world_hierarchy_anchor_id(SharedString::from(id.as_str()));
            }
            // The active node must be a member of the resulting set so the highlight
            // gate stays live (otherwise a Ctrl-remove would orphan the set).
            let next_active = active_after_selection(&next, &id);
            bridge.set_world_hierarchy_selected_ids(string_model(next.clone()));
            // Reflect the whole set into the host (active first) so the inspector
            // and snapshot track the multi-selection, not just the active node.
            let mut ordered = vec![next_active.clone()];
            ordered.extend(next.into_iter().filter(|node_id| node_id != &next_active));
            run_command(&host, &window, move |service| {
                service.select_nodes(&ordered)
            });
        }
    });

    // Expand/collapse is pure view-state: toggle the id in the bridge's collapsed
    // set and rebuild only the hierarchy rows (no editor command).
    bridge.on_toggle_expand({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            set_viewport_context_kind_surfaces(&window, "world");
            let bridge = window.global::<EditorBridge>();
            let id = id.to_string();
            let mut collapsed = id_vec(&bridge.get_world_hierarchy_collapsed());
            if let Some(pos) = collapsed.iter().position(|existing| *existing == id) {
                collapsed.remove(pos);
            } else {
                collapsed.push(id);
            }
            bridge.set_world_hierarchy_collapsed(string_model(collapsed));
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchies_surfaces(&window, &snapshot);
        }
    });

    // Per-row active/visibility toggle.
    bridge.on_set_node_active({
        let host = Rc::clone(host);
        let play_backend = Rc::clone(play_backend);
        let weak = window.as_weak();
        move |id, active| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let id = id.to_string();
            let live_node_id = id.clone();
            let result = run_command(&host, &window, move |service| {
                service.set_node_active(&id, active)
            });
            apply_live_node_edit(&window, &host, &play_backend, &live_node_id, &result);
        }
    });

    // Commit a drag-and-drop reorder. The source carries its id; the target is a
    // visible row index resolved against the current rows model, then mapped to a
    // before/inside/after drop. Self/cycle/root-rule violations come back as a
    // failed command whose console hint still refreshes.
    bridge.on_drop_node({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |source_id, target_index, zone| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_world_hierarchy_drag_active(false);
            let source_id = source_id.to_string();
            let Some(target) = bridge
                .get_world_hierarchy_rows()
                .row_data(target_index.max(0) as usize)
            else {
                return;
            };
            let target_id = target.id.to_string();
            let position = match zone {
                0 => DropPosition::Before,
                2 => DropPosition::After,
                _ => DropPosition::Inside,
            };
            run_command(&host, &window, move |service| {
                service.move_node(&source_id, &target_id, position)
            });
        }
    });

    // The filter text changed; store it on the bridge and rebuild the rows.
    bridge.on_world_hierarchy_filter_changed({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window
                .global::<EditorBridge>()
                .set_world_hierarchy_filter(value);
            set_viewport_context_kind_surfaces(&window, "world");
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchies_surfaces(&window, &snapshot);
        }
    });

    bridge.on_asset_structure_filter_changed({
        let host = Rc::clone(host);
        let asset_preview_frame_requests = Rc::clone(asset_preview_frame_requests);
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window
                .global::<EditorBridge>()
                .set_asset_structure_filter(value);
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchies_surfaces(&window, &snapshot);
            request_viewport_frames(&asset_preview_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    bridge.on_toggle_asset_structure_expand({
        let host = Rc::clone(host);
        let asset_preview_frame_requests = Rc::clone(asset_preview_frame_requests);
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let id = id.to_string();
            let mut collapsed = id_vec(&bridge.get_asset_structure_collapsed());
            if let Some(pos) = collapsed.iter().position(|existing| *existing == id) {
                collapsed.remove(pos);
            } else {
                collapsed.push(id);
            }
            bridge.set_asset_structure_collapsed(string_model(collapsed));
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchies_surfaces(&window, &snapshot);
            request_viewport_frames(&asset_preview_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    bridge.on_select_asset_structure_row({
        let host = Rc::clone(host);
        let asset_preview_frame_requests = Rc::clone(asset_preview_frame_requests);
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            #[cfg(feature = "editor-package-acacia-ui")]
            let asset = bridge.get_asset_structure_selected_asset_id();
            bridge.set_asset_structure_selected_id(id.clone());
            let snapshot = host.borrow().service().snapshot();
            #[cfg(feature = "editor-package-acacia-ui")]
            if snapshot
                .assets
                .iter()
                .any(|entry| entry.id == asset.as_str() && is_ui_document_preview_asset(entry))
            {
                bridge.set_ui_document_selected_asset_id(asset);
                bridge.set_ui_document_selected_element_id(id);
            }
            sync_hierarchies_surfaces(&window, &snapshot);
            sync_inspector_surfaces(&window, &snapshot);
            request_viewport_frames(&asset_preview_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    #[cfg(feature = "editor-package-acacia-ui")]
    bridge.on_set_asset_preview_ui_mode({
        let host = Rc::clone(host);
        let asset_preview_frame_requests = Rc::clone(asset_preview_frame_requests);
        let weak = window.as_weak();
        move |mode| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let mode = mode.clamp(0, 3);
            let bridge = window.global::<EditorBridge>();
            bridge.set_asset_preview_ui_mode(mode);
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchies_surfaces(&window, &snapshot);
            request_viewport_frames(
                &asset_preview_frame_requests,
                VIEWPORT_SETTLE_FRAME_REQUESTS,
            );
        }
    });

    // Live asset search. Stores the text on the bridge (so it survives command
    // refreshes and re-tabbed panels) and rebuilds only the asset grid via the
    // Assets refresh path, which reads the filter back in `set_assets`.
    bridge.on_asset_filter_changed({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.global::<EditorBridge>().set_asset_filter(value);
            let snapshot = host.borrow().service().snapshot();
            sync_hints_surfaces(&window, &snapshot, &[EditorRefreshHint::Assets]);
        }
    });
}
