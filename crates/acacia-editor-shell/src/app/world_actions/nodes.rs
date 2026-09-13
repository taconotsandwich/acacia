use slint::ComponentHandle;

use crate::EditorBridge;

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::{
    apply_live_node_edit, asset_id_for_path, reveal_created_asset, run_command,
};
use super::super::console::push_console_error;
use super::super::surface_sync::sync_hierarchies_surfaces;
use super::super::ActionContext;
use acacia_editor::project_paths::{node_asset_stem, unique_asset_stem};

pub(super) fn wire_world_node_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let bridge = surface.global::<crate::EditorActions>();
    let panel = surface.global::<crate::WorldHierarchyContract>();
    let inspector = surface.global::<crate::InspectorContract>();

    bridge.on_create_node_preset({
        let context = context.clone();
        let weak = window.as_weak();
        move |key| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let key = key.to_string();
            let managed_editor = context.managed_editor().borrow();
            let Some(declaration) = managed_editor
                .node_creations
                .iter()
                .find(|declaration| declaration.id == key)
            else {
                push_console_error(
                    &window,
                    context.session(),
                    context.ui().floating_windows(),
                    format!("Create node failed: managed declaration '{key}' is not loaded."),
                    "world nodes",
                );
                return;
            };
            let Some(dimension) = acacia_editor::state::NodeDimension::from_serialized_key(&declaration.dimension) else {
                push_console_error(
                    &window,
                    context.session(),
                    context.ui().floating_windows(),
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
            run_command(&context, &window, move |session| {
                let components = component_names
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>();
                let (result, _) =
                    session.create_node_with_preset(&base_name, &components, dimension);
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
    // the acacia-rendering3d package.
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    bridge.on_create_primitive_mesh_node({
        let context = context.clone();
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
                    "Primitive mesh node creation is unavailable: acacia-rendering3d is not enabled"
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
            let assets = context.session().borrow().snapshot().assets;
            let name = unique_asset_stem(&assets, "meshes", base);
            run_command(&context, &window, move |session| {
                let (result, _) = session.create_primitive_mesh_node(&shape, &name);
                result
            });
        }
    });

    bridge.on_duplicate_node({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let ids = context.session().borrow().snapshot().selected_node_ids;
            if ids.is_empty() {
                return;
            }
            let result = run_command(&context, &window, move |session| {
                let refs = ids.iter().map(String::as_str).collect::<Vec<_>>();
                let (result, _created) = session.duplicate_nodes(&refs);
                result
            });
            if result.is_success() {
                // The state layer owns selecting the copies: `duplicate_nodes`
                // leaves every fresh copy root selected with the last one active.
                // Just rebuild the surfaces from the new snapshot.
                let snapshot = context.session().borrow().snapshot();
                sync_hierarchies_surfaces(&window, context.ui().floating_windows(), &snapshot);
            }
        }
    });

    panel.on_save_node_asset({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let (node_id, assets, node_name) = {
                let snapshot = context.session().borrow().snapshot();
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
            run_command(&context, &window, move |session| {
                let (result, path) = session.create_node_asset(&node_id, &name);
                let asset_id = path
                    .map(|path| asset_id_for_path(session, &path))
                    .unwrap_or_default();
                reveal_created_asset(session, result, "node-assets", &asset_id)
            });
        }
    });

    inspector.on_apply_node_asset({
        let context = context.clone();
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
            run_command(&context, &window, move |session| {
                session.apply_node_asset_overrides(&entity)
            });
        }
    });

    inspector.on_unpack_node_instance({
        let context = context.clone();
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
            run_command(&context, &window, move |session| {
                session.unpack_node_instance(&entity)
            });
        }
    });

    bridge.on_delete_node({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let ids = context.session().borrow().snapshot().selected_node_ids;
            if ids.is_empty() {
                return;
            }
            let result = run_command(&context, &window, move |session| {
                let refs = ids.iter().map(String::as_str).collect::<Vec<_>>();
                session.delete_nodes(&refs)
            });
            if result.is_success() {
                // The state layer's fallback selection (parent, else a surviving
                // sibling) already collapsed the session-authoritative set
                // correctly (finding E29); just rebuild the surfaces.
                let snapshot = context.session().borrow().snapshot();
                sync_hierarchies_surfaces(&window, context.ui().floating_windows(), &snapshot);
            }
        }
    });

    inspector.on_set_node_active({
        let context = context.clone();
        let weak = window.as_weak();
        move |id, active| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let id = id.to_string();
            let live_node_id = id.clone();
            let result = run_command(&context, &window, move |session| {
                session.set_node_active(&id, active)
            });
            apply_live_node_edit(&window, &context, &live_node_id, &result);
        }
    });
}
