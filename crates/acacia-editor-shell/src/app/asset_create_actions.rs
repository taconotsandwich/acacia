use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::asset_tree::join_asset_folder;
use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorCommandStatus;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::command_helpers::{
    asset_id_for_path, merge_command_hints, reveal_created_asset, run_command,
};
use super::project_paths::{unique_asset_stem, unique_folder_name};

pub(super) fn wire_asset_create_actions(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_create_folder({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let snapshot = host.borrow().service().snapshot();
            let parent = snapshot.asset_browser_folder.clone();
            let name = unique_folder_name(&snapshot.assets, &parent, "NewFolder");
            let folder = join_asset_folder(&parent, &name);
            run_command(&host, &window, move |service| {
                let mut result = service.create_asset_folder(&parent, &name);
                if result.status != EditorCommandStatus::Failed {
                    merge_command_hints(&mut result, service.set_asset_browser_folder(&folder));
                }
                result
            });
        }
    });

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

    bridge.on_create_data_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |type_name| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let type_name = type_name.to_string();
            let assets = host.borrow().service().snapshot().assets;
            let name = unique_asset_stem(&assets, "data", &type_name);
            run_command(&host, &window, move |service| {
                let (result, asset_id) = service.create_data_asset(&type_name, &name);
                reveal_created_asset(service, result, "data", &asset_id.unwrap_or_default())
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

    bridge.on_create_script({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let assets = host.borrow().service().snapshot().assets;
            let name = unique_asset_stem(&assets, "scripts", "NewScript");
            run_command(&host, &window, move |service| {
                let result = service.create_script_asset(&name);
                let asset_id = asset_id_for_path(service, &format!("assets/scripts/{name}.cs"));
                reveal_created_asset(service, result, "scripts", &asset_id)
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
