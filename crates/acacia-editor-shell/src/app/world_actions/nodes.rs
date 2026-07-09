use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor_runtime::RuntimePlayBackend;
use slint::ComponentHandle;

use crate::managed_editor::ManagedEditorDeclarations;
use crate::{EditorBridge, MainWindow};

use super::super::command_helpers::{
    apply_live_node_edit, asset_id_for_path, reveal_created_asset, run_command,
};
use super::super::console::push_console_error;
use super::super::model_helpers::string_model;
use super::super::project_paths::{node_asset_stem, unique_asset_stem};
use super::super::selection_helpers::effective_selection;
use super::super::surface_sync::sync_hierarchies_surfaces;

pub(super) fn wire_world_node_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    managed_editor: &Rc<RefCell<ManagedEditorDeclarations>>,
) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_create_node_preset({
        let host = Rc::clone(host);
        let managed_editor = Rc::clone(managed_editor);
        let weak = window.as_weak();
        move |key| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let key = key.to_string();
            let managed_editor = managed_editor.borrow();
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
                let (result, _) =
                    service.create_node_with_preset(&base_name, &components, dimension);
                result
            });
        }
    });

    // Node > Create > Primitive (dogfood finding E9's mesh-primitive track):
    // composes the same primitive-mesh ASSET creation the Assets panel's "New
    // Cube" etc. already do with a scene node that references it, so the
    // result is immediately visible instead of a blank MeshFilter3D. Gated the
    // same way as the asset-only entries: the build feature wraps whether the
    // callback exists at all, `can-create-primitive-mesh` (checked again here,
    // not just in the menu's `if`) reflects whether the OPEN PROJECT enabled
    // the acacia-render3d package.
    #[cfg(feature = "editor-package-acacia-render3d")]
    bridge.on_create_primitive_mesh_node({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |shape| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !window
                .global::<EditorBridge>()
                .get_can_create_primitive_mesh()
            {
                tracing::warn!(
                    "Primitive mesh node creation is unavailable: acacia-render3d is not enabled"
                );
                return;
            }
            let shape = shape.to_string();
            let base = match shape.as_str() {
                "cube" => "Cube",
                "sphere" => "Sphere",
                "plane" => "Plane",
                "capsule" => "Capsule",
                _ => "Mesh",
            };
            let assets = host.borrow().service().snapshot().assets;
            let name = unique_asset_stem(&assets, "meshes", base);
            run_command(&host, &window, move |service| {
                let (result, _) = service.create_primitive_mesh_node(&shape, &name);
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
            let active = host.borrow().service().snapshot().selected_node_id;
            let ids = effective_selection(&window, &active);
            if ids.is_empty() {
                return;
            }
            let new_ids = Rc::new(RefCell::new(Vec::new()));
            let result = run_command(&host, &window, {
                let new_ids = Rc::clone(&new_ids);
                move |service| {
                    let refs = ids.iter().map(String::as_str).collect::<Vec<_>>();
                    let (result, created) = service.duplicate_nodes(&refs);
                    *new_ids.borrow_mut() = created;
                    result
                }
            });
            if result.is_success() {
                // Select every fresh copy root (the panel's multi-selection set
                // supports it), extending the single-node path's "select the
                // copy" across the whole batch. The state layer left the last
                // copy active, which is a member of this set.
                let snapshot = host.borrow().service().snapshot();
                window
                    .global::<EditorBridge>()
                    .set_world_hierarchy_selected_ids(string_model(new_ids.borrow().clone()));
                sync_hierarchies_surfaces(&window, &snapshot);
            }
        }
    });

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
            if result.is_success() {
                // Reflect the state layer's fallback selection (parent, else a
                // surviving sibling) instead of forcing the hierarchy selection
                // to empty (finding E29).
                let snapshot = host.borrow().service().snapshot();
                let fallback_ids = if snapshot.selected_node_id.is_empty() {
                    Vec::new()
                } else {
                    vec![snapshot.selected_node_id.clone()]
                };
                window
                    .global::<EditorBridge>()
                    .set_world_hierarchy_selected_ids(string_model(fallback_ids));
                sync_hierarchies_surfaces(&window, &snapshot);
            }
        }
    });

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
}
