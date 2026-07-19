use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
#[cfg(any(
    feature = "editor-package-acacia-render",
    feature = "editor-package-acacia-render3d",
    feature = "editor-package-acacia-ui"
))]
use slint::ComponentHandle;

#[cfg(any(
    feature = "editor-package-acacia-render",
    feature = "editor-package-acacia-render3d",
    feature = "editor-package-acacia-ui"
))]
use crate::EditorBridge;
use crate::MainWindow;

#[cfg(feature = "editor-package-acacia-ui")]
use super::super::command_helpers::asset_id_for_path;
#[cfg(any(
    feature = "editor-package-acacia-render",
    feature = "editor-package-acacia-render3d",
    feature = "editor-package-acacia-ui"
))]
use super::super::command_helpers::{reveal_created_asset, run_command};
#[cfg(any(
    feature = "editor-package-acacia-render",
    feature = "editor-package-acacia-render3d",
    feature = "editor-package-acacia-ui"
))]
use super::super::project_paths::unique_asset_stem;

pub(super) fn wire_package_asset_create_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
) {
    #[cfg(not(any(
        feature = "editor-package-acacia-render",
        feature = "editor-package-acacia-render3d",
        feature = "editor-package-acacia-ui"
    )))]
    let _ = (window, host);

    #[cfg(any(
        feature = "editor-package-acacia-render",
        feature = "editor-package-acacia-render3d",
        feature = "editor-package-acacia-ui"
    ))]
    let bridge = window.global::<crate::EditorActions>();

    #[cfg(feature = "editor-package-acacia-render")]
    bridge.on_create_material({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !window.global::<EditorBridge>().get_can_create_material() {
                tracing::warn!("Material creation is unavailable: acacia-render is not enabled");
                return;
            }
            let assets = host.borrow().service().snapshot().assets;
            let name = unique_asset_stem(&assets, "materials", "Material");
            run_command(&host, &window, move |service| {
                let (result, asset_id) = service.create_material(&name, [1.0, 1.0, 1.0, 1.0]);
                reveal_created_asset(service, result, "materials", &asset_id.unwrap_or_default())
            });
        }
    });

    #[cfg(feature = "editor-package-acacia-graph")]
    bridge.on_create_shader_graph({
        let host = Rc::clone(host);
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
            let assets = host.borrow().service().snapshot().assets;
            let name = unique_asset_stem(&assets, "graphs", "ShaderGraph");
            run_command(&host, &window, move |service| {
                let (result, asset_id) = service.create_shader_graph(&name);
                reveal_created_asset(service, result, "graphs", &asset_id.unwrap_or_default())
            });
        }
    });

    #[cfg(feature = "editor-package-acacia-ui")]
    bridge.on_create_ui_document({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !window.global::<EditorBridge>().get_can_create_ui_document() {
                tracing::warn!("UI document creation is unavailable: acacia-ui is not enabled");
                return;
            }
            let assets = host.borrow().service().snapshot().assets;
            let name = unique_asset_stem(&assets, "ui", "UIDocument");
            run_command(&host, &window, move |service| {
                let (result, path) = service.create_ui_document(&name);
                let asset_id = path
                    .map(|path| asset_id_for_path(service, &path))
                    .unwrap_or_default();
                reveal_created_asset(service, result, "ui", &asset_id)
            });
        }
    });

    #[cfg(feature = "editor-package-acacia-render3d")]
    bridge.on_create_primitive_mesh({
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
                    "Primitive mesh creation is unavailable: acacia-render3d is not enabled"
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
                let (result, asset_id) = service.create_primitive_mesh(&shape, &name);
                reveal_created_asset(service, result, "meshes", &asset_id.unwrap_or_default())
            });
        }
    });
}
