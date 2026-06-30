use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorCommandResult;
use acacia_editor_runtime::RuntimePlayBackend;
use slint::{ComponentHandle, SharedString};

use crate::{EditorBridge, MainWindow};

use super::command_helpers::{apply_live_node_edit, note_settings_apply_on_next_play, run_command};
use super::inspector_helpers::{
    array_path_from_field_key, component_array_op_from, layer_mask_bit_set, reparent_mark_status,
};
use super::model_helpers::{id_vec, string_model};
use super::surface_sync::{sync_hierarchies_surfaces, sync_inspector_surfaces};
use super::{apply_refresh, request_viewport_frames, VIEWPORT_SINGLE_FRAME_REQUEST};

pub(super) fn wire_inspector_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    playing: &Rc<RefCell<bool>>,
    asset_preview_frame_requests: &Rc<RefCell<u8>>,
) {
    let reparent_source: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let bridge = window.global::<EditorBridge>();

    bridge.on_rename_node({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |name| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            let name = name.to_string();
            run_command(&host, &window, move |service| {
                service.rename_node(&node_id, &name)
            });
        }
    });

    // Inline Transform edits from the inspector. The widget reports its field
    // key ("position"/"rotation"/"scale") and the raw text; invalid input is
    // rejected by the service and reported to the console without mutating.
    bridge.on_edit_transform_field({
        let host = Rc::clone(host);
        let play_backend = Rc::clone(play_backend);
        let weak = window.as_weak();
        move |field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            let field = field.to_string();
            let value = value.to_string();
            let live_node_id = node_id.clone();
            let result = run_command(&host, &window, move |service| {
                service.set_node_transform_field(&node_id, &field, &value)
            });
            apply_live_node_edit(&window, &host, &play_backend, &live_node_id, &result);
        }
    });

    // Inline component-field edits from the inspector's bool/enum/text widgets.
    // The widget reports the component key, the descriptor field name, and the
    // raw text; the service parses per the field type and rejects bad input to
    // the console without mutating.
    bridge.on_edit_component_field({
        let host = Rc::clone(host);
        let play_backend = Rc::clone(play_backend);
        let weak = window.as_weak();
        move |component, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            let component = component.to_string();
            let field = field.to_string();
            let value = value.to_string();
            let live_node_id = node_id.clone();
            let result = run_command(&host, &window, move |service| {
                service.set_node_component_field(&node_id, &component, &field, &value)
            });
            apply_live_node_edit(&window, &host, &play_backend, &live_node_id, &result);
        }
    });

    // Structure edits (insert / remove / move) on an expanded array field. The
    // dispatching row passes the inspector target node id directly, so this edits
    // the named node without touching the selection. `route` selects the write
    // path the row's own dispatch resolved ("script" routes to the script-array
    // mutation, anything else to the component-array mutation). `field_key` is
    // reduced to the bare array path; an unmappable op/index (e.g. move-up at the
    // top, an unknown op) silently no-ops here.
    bridge.on_edit_array({
        let host = Rc::clone(host);
        let play_backend = Rc::clone(play_backend);
        let weak = window.as_weak();
        move |route, node_id, component, field_key, op, index| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let node_id = node_id.to_string();
            if node_id.is_empty() {
                return;
            }
            let Some(array_op) = component_array_op_from(&op, index) else {
                return;
            };
            let route = route.to_string();
            let component = component.to_string();
            let path = array_path_from_field_key(&field_key).to_string();
            let live_node_id = node_id.clone();
            let result = run_command(&host, &window, move |service| {
                if route == "script" {
                    service.mutate_node_script_array(&node_id, &component, &path, array_op)
                } else {
                    service.mutate_node_component_array(&node_id, &component, &path, array_op)
                }
            });
            apply_live_node_edit(&window, &host, &play_backend, &live_node_id, &result);
        }
    });

    // Inline script-field edits from the inspector's bool/text widgets. The
    // widget reports the script key, the serialized field name, and the raw
    // text; the service coerces it to the existing value's type and rejects bad
    // input to the console without mutating.
    bridge.on_edit_script_field({
        let host = Rc::clone(host);
        let play_backend = Rc::clone(play_backend);
        let weak = window.as_weak();
        move |script, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            let script = script.to_string();
            let field = field.to_string();
            let value = value.to_string();
            let live_node_id = node_id.clone();
            let result = run_command(&host, &window, move |service| {
                service.set_node_script_field(&node_id, &script, &field, &value)
            });
            apply_live_node_edit(&window, &host, &play_backend, &live_node_id, &result);
        }
    });

    // Inline edits of an editable asset field from the inspector (currently
    // material `.acaciadata` sources). The inspector target is the asset, so the
    // target id is the asset id; `field` is the row's raw TOML key with no
    // section prefix. The service validates and journals the edit and rejects
    // bad input to the console without mutating.
    bridge.on_edit_asset_field({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if asset_id.is_empty() {
                return;
            }
            let field = field.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_asset_field(&asset_id, &field, &value)
            });
        }
    });

    // Inline edits of a project-settings field from the inspector. The inspector
    // target is the project-settings target (empty target id), so the field-key
    // already carries the category prefix editor-core assigned
    // (`"physics/gravity"`, indexed `"layers/layer_names[3]"`) and is forwarded
    // verbatim. The service validates/clamps against the field's schema, rewrites
    // just the edited key in the provider's `ProjectSettings/<key>.acaciadata`
    // file, journals it for undo/redo, and reports bad input to the console
    // without mutating.
    bridge.on_edit_project_setting({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let playing = Rc::clone(playing);
        move |field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let field = field.to_string();
            let value = value.to_string();
            let playing_now = *playing.borrow();
            run_command(&host, &window, move |service| {
                let result = service.set_project_setting(&field, &value);
                note_settings_apply_on_next_play(service, &result, playing_now);
                result
            });
        }
    });

    bridge.on_select_ui_element({
        let host = Rc::clone(host);
        let asset_preview_frame_requests = Rc::clone(asset_preview_frame_requests);
        let weak = window.as_weak();
        move |asset, element| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_id(element.clone());
            bridge.set_ui_document_selected_asset_id(asset);
            bridge.set_ui_document_selected_element_id(element);
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
            sync_hierarchies_surfaces(&window, &snapshot);
            request_viewport_frames(&asset_preview_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    bridge.on_edit_ui_element_field({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, element, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_ui_document_selected_asset_id(asset.clone());
            bridge.set_ui_document_selected_element_id(element.clone());
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_id(element.clone());
            let asset = asset.to_string();
            let element = element.to_string();
            let field = field.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_ui_document_element_field(&asset, &element, &field, &value)
            });
        }
    });

    bridge.on_edit_ui_stylesheet_field({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, href, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_ui_document_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            let asset = asset.to_string();
            let href = href.to_string();
            let field = field.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_ui_document_stylesheet_field(&asset, &href, &field, &value)
            });
        }
    });

    bridge.on_edit_ui_style_property({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, element, property, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_ui_document_selected_asset_id(asset.clone());
            bridge.set_ui_document_selected_element_id(element.clone());
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_id(element.clone());
            let asset = asset.to_string();
            let element = element.to_string();
            let property = property.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_ui_document_style_property(&asset, &element, &property, &value)
            });
        }
    });

    bridge.on_edit_node_asset_field({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, node, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_id(node.clone());
            let asset = asset.to_string();
            let node = node.to_string();
            let field = field.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_node_asset_node_field(&asset, &node, &field, &value)
            });
        }
    });

    bridge.on_edit_css_stylesheet_field({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_id(field.clone());
            let asset = asset.to_string();
            let field = field.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_css_stylesheet_field(&asset, &field, &value)
            });
        }
    });

    bridge.on_insert_ui_template({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, parent, template| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let asset_id = asset.to_string();
            let parent_id = parent.to_string();
            let template_key = template.to_string();
            let (result, inserted_id) = {
                let mut host = host.borrow_mut();
                host.service_mut()
                    .insert_ui_document_template(&asset_id, &parent_id, &template_key)
            };
            if result.is_success() {
                if let Some(inserted_id) = inserted_id {
                    bridge.set_ui_document_selected_asset_id(SharedString::from(asset_id.as_str()));
                    bridge.set_ui_document_selected_element_id(SharedString::from(
                        inserted_id.as_str(),
                    ));
                    bridge.set_asset_structure_selected_asset_id(SharedString::from(
                        asset_id.as_str(),
                    ));
                    bridge
                        .set_asset_structure_selected_id(SharedString::from(inserted_id.as_str()));
                }
            }
            apply_refresh(&window, &host, &result.refresh_hints);
        }
    });

    bridge.on_prepare_ui_document_authoring({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = asset.to_string();
            run_command(&host, &window, move |service| {
                service.prepare_ui_document_authoring_ids(&asset_id)
            });
        }
    });

    bridge.on_toggle_ui_document_section({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_ui_document_section_collapsed(!bridge.get_ui_document_section_collapsed());
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
        }
    });

    // Pure per-row decode for the layer-mask checklist (window-local, like the
    // floating copy in `dock_floating_panel`).
    bridge.on_layer_mask_bit_set(|raw_mask, bit| layer_mask_bit_set(raw_mask.as_str(), bit));

    // Toggle one bit of a layer-mask field from the inspector checklist. The bit
    // flip is computed here in `u32` (Slint `int` is `i32`, so the high bit cannot
    // round-trip through Slint arithmetic); the resulting mask is committed
    // through the SAME service write the row's plain-value commit uses, so the
    // edit is journaled and undone identically to a typed value. `route` selects
    // which write path applies, matching the inspector row's own dispatch.
    bridge.on_edit_layer_mask_bit({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let playing = Rc::clone(playing);
        move |route, component, field_key, raw_mask, bit, checked| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Bits outside the 32-layer range are ignored; the mask parse falls
            // back to 0 so a malformed raw value clears to a known state rather
            // than aborting the edit.
            if !(0..32).contains(&bit) {
                return;
            }
            let current = raw_mask.trim().parse::<u32>().unwrap_or(0);
            let bit_value = 1u32 << bit;
            let new_mask = if checked {
                current | bit_value
            } else {
                current & !bit_value
            };
            let value = new_mask.to_string();
            let route = route.to_string();
            let component = component.to_string();
            let field_key = field_key.to_string();
            let target_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            let playing_now = *playing.borrow();
            run_command(&host, &window, move |service| {
                let needs_target = route != "project-settings";
                if needs_target && target_id.is_empty() {
                    return EditorCommandResult::no_op(
                        "no inspector target for layer-mask edit",
                        "edit-layer-mask-bit",
                        Vec::new(),
                    );
                }
                match route.as_str() {
                    "script" => {
                        service.set_node_script_field(&target_id, &component, &field_key, &value)
                    }
                    "asset" => service.set_asset_field(&target_id, &field_key, &value),
                    "project-settings" => {
                        let result = service.set_project_setting(&field_key, &value);
                        note_settings_apply_on_next_play(service, &result, playing_now);
                        result
                    }
                    // Default route is a node component field.
                    _ => {
                        service.set_node_component_field(&target_id, &component, &field_key, &value)
                    }
                }
            });
        }
    });

    bridge.on_set_inspector_locked({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |locked| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, move |service| {
                service.set_inspector_locked(locked)
            });
        }
    });

    bridge.on_set_inspector_debug({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |debug| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, move |service| {
                service.set_inspector_debug(debug)
            });
        }
    });

    bridge.on_component_filter_changed({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.global::<EditorBridge>().set_component_filter(value);
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
        }
    });

    // A reference picker opened. Picker-open state is MAIN-owned: set the kind /
    // asset-kind (and reset the search filter) on the MAIN bridge, then
    // sync_inspector_surfaces mirrors them to every window through
    // copy_bridge_view_state before each window's sink computes its options. A
    // floating window forwards this here, so a floating picker reads the same
    // main-owned state and never has its kind clobbered by the view-state mirror.
    bridge.on_reference_picker_opened({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |kind, asset_kind| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_reference_kind(kind);
            bridge.set_reference_asset_kind(asset_kind);
            bridge.set_reference_filter(SharedString::new());
            // Fresh picker = fully expanded (empty collapsed set), on the
            // main-owned state so the view-state mirror distributes it.
            bridge.set_reference_collapsed_folders(string_model(Vec::new()));
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
        }
    });

    bridge.on_reference_filter_changed({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.global::<EditorBridge>().set_reference_filter(value);
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
        }
    });

    // Expand/collapse a picker folder is pure view-state: flip the folder's
    // membership in the collapsed set (empty = fully expanded, so the first
    // toggle collapses) and re-push the picker options. Mirrors `on_toggle_expand`.
    bridge.on_reference_toggle_folder({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |path| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let path = path.to_string();
            let mut collapsed = id_vec(&bridge.get_reference_collapsed_folders());
            if let Some(pos) = collapsed.iter().position(|existing| *existing == path) {
                collapsed.remove(pos);
            } else {
                collapsed.push(path);
            }
            bridge.set_reference_collapsed_folders(string_model(collapsed));
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
        }
    });

    bridge.on_attach_component({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |kind, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let kind = kind.to_string();
            let value = value.to_string();
            let bridge = window.global::<EditorBridge>();
            let node_id = bridge.get_inspector_target_id().to_string();
            if node_id.is_empty() {
                return;
            }
            bridge.set_component_filter(SharedString::new());
            if kind == "Script" {
                run_command(&host, &window, move |service| {
                    service.attach_script_to_node(&node_id, &value)
                });
            } else {
                run_command(&host, &window, move |service| {
                    service.attach_component_to_node(&node_id, &value)
                });
            }
        }
    });

    bridge.on_detach_script({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |script| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let script = script.to_string();
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.detach_script_from_node(&node_id, &script)
            });
        }
    });

    bridge.on_remove_component({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |component| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let component = component.to_string();
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.remove_component_from_node(&node_id, &component)
            });
        }
    });

    bridge.on_reset_component({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |component| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let component = component.to_string();
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.reset_component_on_node(&node_id, &component)
            });
        }
    });

    bridge.on_set_script_enabled({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |script, enabled| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let script = script.to_string();
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.set_script_enabled_on_node(&node_id, &script, enabled)
            });
        }
    });

    // Collapsible-section fold toggles. Pure UI state owned by the editor core:
    // an Inspector-only refresh, never pushed to the undo history.
    bridge.on_toggle_section_fold({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |fold_key| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let fold_key = fold_key.to_string();
            run_command(&host, &window, move |service| {
                service.toggle_section_fold(&fold_key)
            });
        }
    });

    bridge.on_set_all_sections_folded({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |collapsed| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, move |service| {
                service.set_all_sections_folded(collapsed)
            });
        }
    });

    // Revert one overridden node_asset-instance property to the node_asset baseline. The
    // row reports (component, field); the entity is the current selection.
    bridge.on_revert_field({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |component, field| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let component = component.to_string();
            let field = field.to_string();
            let entity = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if entity.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.revert_instance_property(&entity, &component, &field)
            });
        }
    });

    // Revert every override on the selected node's node instance.
    bridge.on_revert_all({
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
                service.revert_all_instance_overrides(&entity)
            });
        }
    });

    // Step 1 of reparent: remember the currently selected node as the source and
    // surface which node is marked via a small status prop. No command runs.
    bridge.on_mark_reparent_source({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let reparent_source = Rc::clone(&reparent_source);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let (selected_id, selected_name) = {
                let host = host.borrow();
                let snapshot = host.service().snapshot();
                (snapshot.selected_node_id, snapshot.selected_node_name)
            };
            if selected_id.is_empty() {
                *reparent_source.borrow_mut() = None;
                window
                    .global::<EditorBridge>()
                    .set_reparent_mark_status(SharedString::from(""));
            } else {
                window
                    .global::<EditorBridge>()
                    .set_reparent_mark_status(SharedString::from(
                        reparent_mark_status(&selected_name).as_str(),
                    ));
                *reparent_source.borrow_mut() = Some(selected_id);
            }
        }
    });

    // Step 2 of reparent: attach the marked source under the current selection,
    // then clear the mark. A rejected move (cycle / single-root / stale id) comes
    // back as a `Failed` result whose hints still include `Console`, so the same
    // `run_command` path refreshes the console with the failure.
    bridge.on_move_into_selected({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let reparent_source = Rc::clone(&reparent_source);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Some(source) = reparent_source.borrow().clone() else {
                return;
            };
            let target = host.borrow().service().snapshot().selected_node_id;
            if target.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.reparent_node(&source, Some(&target))
            });
            *reparent_source.borrow_mut() = None;
            window
                .global::<EditorBridge>()
                .set_reparent_mark_status(SharedString::from(""));
        }
    });
}
