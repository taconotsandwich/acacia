#[cfg(any(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-rendering3d",
    feature = "editor-package-acacia-ui"
))]
use slint::ComponentHandle;

#[cfg(any(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-rendering3d",
    feature = "editor-package-acacia-ui"
))]
use crate::EditorBridge;

use super::super::action_surface::ActionSurface;
#[cfg(feature = "editor-package-acacia-ui")]
use super::super::command_helpers::asset_id_for_path;
#[cfg(any(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-rendering3d",
    feature = "editor-package-acacia-ui"
))]
use super::super::command_helpers::{reveal_created_asset, run_command};
use super::super::ActionContext;
#[cfg(any(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-rendering3d",
    feature = "editor-package-acacia-ui"
))]
use acacia_editor::project_paths::unique_asset_stem;

pub(super) fn wire_package_asset_create_actions(
    surface: ActionSurface<'_>,
    context: &ActionContext,
) {
    let window = surface.main_window();
    #[cfg(not(any(
        feature = "editor-package-acacia-rendering",
        feature = "editor-package-acacia-rendering3d",
        feature = "editor-package-acacia-ui"
    )))]
    let _ = (window, context);

    #[cfg(any(
        feature = "editor-package-acacia-rendering",
        feature = "editor-package-acacia-rendering3d",
        feature = "editor-package-acacia-ui"
    ))]
    let bridge = surface.global::<crate::EditorActions>();

    #[cfg(feature = "editor-package-acacia-rendering")]
    bridge.on_create_material({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !window.global::<EditorBridge>().get_can_create_material() {
                tracing::warn!("Material creation is unavailable: acacia-rendering is not enabled");
                return;
            }
            let assets = context.session().borrow().snapshot().assets;
            let name = unique_asset_stem(&assets, "materials", "Material");
            run_command(&context, &window, move |session| {
                let (result, asset_id) = session.create_material(&name, [1.0, 1.0, 1.0, 1.0]);
                reveal_created_asset(session, result, "materials", &asset_id.unwrap_or_default())
            });
        }
    });

    #[cfg(feature = "editor-package-acacia-graph")]
    bridge.on_create_shader_graph({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !window
                .global::<EditorBridge>()
                .get_can_create_shader_graph()
            {
                tracing::warn!("Shader Graph creation is unavailable: acacia-graph is not enabled");
                return;
            }
            let assets = context.session().borrow().snapshot().assets;
            let name = unique_asset_stem(&assets, "graphs", "ShaderGraph");
            run_command(&context, &window, move |session| {
                let (result, asset_id) = session.create_shader_graph(&name);
                reveal_created_asset(session, result, "graphs", &asset_id.unwrap_or_default())
            });
        }
    });

    #[cfg(feature = "editor-package-acacia-ui")]
    bridge.on_create_ui_document({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !window.global::<EditorBridge>().get_can_create_ui_document() {
                tracing::warn!("UI document creation is unavailable: acacia-ui is not enabled");
                return;
            }
            let assets = context.session().borrow().snapshot().assets;
            let name = unique_asset_stem(&assets, "ui", "UIDocument");
            run_command(&context, &window, move |session| {
                let (result, path) = session.create_ui_document(&name);
                let asset_id = path
                    .map(|path| asset_id_for_path(session, &path))
                    .unwrap_or_default();
                reveal_created_asset(session, result, "ui", &asset_id)
            });
        }
    });

    #[cfg(feature = "editor-package-acacia-rendering3d")]
    bridge.on_create_primitive_mesh({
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
                    "Primitive mesh creation is unavailable: acacia-rendering3d is not enabled"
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
                let (result, asset_id) = session.create_primitive_mesh(&shape, &name);
                reveal_created_asset(session, result, "meshes", &asset_id.unwrap_or_default())
            });
        }
    });
}
