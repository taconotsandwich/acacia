#[cfg(any(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-graph",
    feature = "editor-package-acacia-rendering3d",
    feature = "editor-package-acacia-ui"
))]
use slint::ComponentHandle;

#[cfg(any(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-graph",
    feature = "editor-package-acacia-rendering3d",
    feature = "editor-package-acacia-ui"
))]
use crate::EditorBridge;

use super::super::action_surface::ActionSurface;
#[cfg(any(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-graph",
    feature = "editor-package-acacia-rendering3d",
    feature = "editor-package-acacia-ui"
))]
use super::super::command_helpers::run_command;
use super::super::ActionContext;
#[cfg(any(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-graph",
    feature = "editor-package-acacia-rendering3d",
    feature = "editor-package-acacia-ui"
))]
use acacia_editor::session::AssetCreation;

pub(super) fn wire_package_asset_create_actions(
    surface: ActionSurface<'_>,
    context: &ActionContext,
) {
    let window = surface.main_window();
    #[cfg(not(any(
        feature = "editor-package-acacia-rendering",
        feature = "editor-package-acacia-graph",
        feature = "editor-package-acacia-rendering3d",
        feature = "editor-package-acacia-ui"
    )))]
    let _ = (window, context);

    #[cfg(any(
        feature = "editor-package-acacia-rendering",
        feature = "editor-package-acacia-graph",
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
            run_command(&context, &window, |session| {
                session.create_and_select_asset(AssetCreation::Material)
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
            run_command(&context, &window, |session| {
                session.create_and_select_asset(AssetCreation::ShaderGraph)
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
            run_command(&context, &window, |session| {
                session.create_and_select_asset(AssetCreation::UiDocument)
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
            run_command(&context, &window, |session| {
                session.create_and_select_asset(AssetCreation::PrimitiveMesh(shape.as_str()))
            });
        }
    });
}
