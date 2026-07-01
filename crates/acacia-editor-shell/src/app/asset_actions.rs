use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::asset_tree::join_asset_folder;
use acacia_editor::host::EditorHost;
use acacia_editor::service::{EditorCommandResult, EditorCommandStatus, EditorRefreshHint};
use acacia_editor::state::ConsoleEntry;
use slint::ComponentHandle;

#[cfg(feature = "editor-package-acacia-render")]
use crate::viewport::ViewportRenderer;
#[cfg(not(feature = "editor-package-acacia-render"))]
use crate::viewport_base::ViewportRenderer;
use crate::{EditorBridge, MainWindow};

use super::command_helpers::{
    asset_id_for_path, merge_command_hints, parse_labels, reveal_created_asset, run_command,
};
use super::console::{push_console_entry_synced, push_console_info};
use super::project_paths::{
    project_relative_path, selected_asset_paths, unique_asset_stem, unique_folder_name,
};

pub(super) fn wire_asset_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    project_root: &Rc<PathBuf>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_select_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let id = id.to_string();
            run_command(&host, &window, move |service| service.select_asset(&id));
        }
    });

    bridge.on_open_reference_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let id = id.to_string();
            if id.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| service.select_asset(&id));
        }
    });

    // Switch the inspector to the project-settings target from the Window menu.
    // This is plain view-mode state in editor-core: it repopulates the inspector
    // with one section per injected settings category and survives a refresh; a
    // later node/asset selection clears it and restores the normal inspector.
    bridge.on_select_project_settings({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, move |service| {
                service.select_project_settings()
            });
        }
    });

    // Scope the asset browser to a folder (left-pane click). "" selects the root.
    // An Assets-only refresh re-filters the grid and re-points the breadcrumb.
    bridge.on_select_folder({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |path| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let path = path.to_string();
            run_command(&host, &window, move |service| {
                service.set_asset_browser_folder(&path)
            });
        }
    });

    // Import opens a native file picker rooted at the project. The chosen path is
    // rebased to a project-relative string when it lands inside the project;
    // otherwise the absolute path is passed so the service rejects it and reports
    // the error to the console.
    bridge.on_import_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let project_root = Rc::clone(project_root);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let root = Rc::clone(&project_root);
            let Some(picked) = rfd::FileDialog::new()
                .set_directory(root.as_path())
                .pick_file()
            else {
                return;
            };
            let arg = project_relative_path(&root, &picked)
                .unwrap_or_else(|| picked.to_string_lossy().into_owned());
            run_command(&host, &window, move |service| service.import_asset(&arg));
        }
    });

    bridge.on_reimport_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = host.borrow().service().snapshot().selected_asset_id;
            if asset_id.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.reimport_asset(&asset_id)
            });
        }
    });

    bridge.on_reimport_stale_assets({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| service.reimport_stale_assets());
        }
    });

    bridge.on_refresh_assets({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| service.refresh_assets());
        }
    });

    // Create menu. Each wire creates an asset under a fixed folder with a
    // uniquified default name, then scopes the browser to that folder and selects
    // the new asset so the user can rename it inline via the selection strip.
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
            // Seed the file stem from the type's short name so a created LootData
            // is `LootData.acaciadata`, uniquified against existing data assets.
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

    bridge.on_rename_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |new_name| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = host.borrow().service().snapshot().selected_asset_id;
            if asset_id.is_empty() {
                return;
            }
            let new_name = new_name.to_string();
            run_command(&host, &window, move |service| {
                service.rename_asset(&asset_id, &new_name)
            });
        }
    });

    bridge.on_set_asset_labels({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |labels| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = host.borrow().service().snapshot().selected_asset_id;
            if asset_id.is_empty() {
                return;
            }
            let labels = parse_labels(labels.as_str());
            run_command(&host, &window, move |service| {
                service.set_asset_labels(&asset_id, labels)
            });
        }
    });

    // Move opens a native save dialog seeded with the current asset name. The
    // chosen destination is rebased to a project-relative path; an outside-project
    // pick is passed through so the service rejects it and reports to the console.
    bridge.on_move_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let project_root = Rc::clone(project_root);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let root = Rc::clone(&project_root);
            let (asset_id, current_name) = {
                let h = host.borrow();
                let snap = h.service().snapshot();
                let name = snap
                    .assets
                    .iter()
                    .find(|a| a.id == snap.selected_asset_id)
                    .map(|a| a.name.clone())
                    .unwrap_or_default();
                (snap.selected_asset_id, name)
            };
            if asset_id.is_empty() {
                return;
            }
            let Some(picked) = rfd::FileDialog::new()
                .set_directory(root.as_path())
                .set_file_name(&current_name)
                .save_file()
            else {
                return;
            };
            let arg = project_relative_path(&root, &picked)
                .unwrap_or_else(|| picked.to_string_lossy().into_owned());
            run_command(&host, &window, move |service| {
                service.move_asset(&asset_id, &arg)
            });
        }
    });

    bridge.on_delete_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| service.delete_selected_asset());
        }
    });

    // Open the selected asset in the OS default application.
    bridge.on_open_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let project_root = Rc::clone(project_root);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Some((relative, absolute)) = selected_asset_paths(&host, project_root.as_path())
            else {
                return;
            };
            match opener::open(&absolute) {
                Ok(()) => push_console_info(
                    &window,
                    &host,
                    format!("Opened {relative} in the default app."),
                    "assets",
                ),
                Err(err) => push_console_entry_synced(
                    &window,
                    &host,
                    ConsoleEntry::error(format!("Failed to open {relative}: {err}"), "assets"),
                ),
            }
        }
    });

    // Reveal the selected asset in the OS file manager.
    bridge.on_reveal_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let project_root = Rc::clone(project_root);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Some((relative, absolute)) = selected_asset_paths(&host, project_root.as_path())
            else {
                return;
            };
            match opener::reveal(&absolute) {
                Ok(()) => push_console_info(
                    &window,
                    &host,
                    format!("Revealed {relative} in the file manager."),
                    "assets",
                ),
                Err(err) => push_console_entry_synced(
                    &window,
                    &host,
                    ConsoleEntry::error(format!("Failed to reveal {relative}: {err}"), "assets"),
                ),
            }
        }
    });

    // Instantiate the selected node-asset into the world. When exactly one node is
    // selected it becomes the parent; otherwise the instance is created as a root.
    bridge.on_instantiate_node_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let (asset_path, asset_kind, selected_node) = {
                let snapshot = host.borrow().service().snapshot();
                let (path, kind) = snapshot
                    .assets
                    .iter()
                    .find(|asset| asset.id == snapshot.selected_asset_id)
                    .map(|asset| (asset.path.clone(), asset.kind.clone()))
                    .unwrap_or_default();
                (path, kind, snapshot.selected_node_id)
            };
            if asset_path.is_empty() || asset_kind != "Node" {
                return;
            }
            let parent = (!selected_node.is_empty()).then_some(selected_node);
            run_command(&host, &window, move |service| {
                match service.instantiate_node_asset(&asset_path, parent) {
                    Ok(new_node_id) => {
                        let mut result = EditorCommandResult::succeeded(
                            format!("Instantiated node asset {asset_path}."),
                            "world",
                            vec![EditorRefreshHint::World, EditorRefreshHint::Console],
                        );
                        merge_command_hints(&mut result, service.select_node(&new_node_id));
                        result
                    }
                    Err(result) => result,
                }
            });
        }
    });

    // Cross-panel drop: an Assets-panel asset row was dropped onto a hierarchy
    // node row. Only node assets instantiate under the drop target.
    bridge.on_drop_asset_onto_node({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset_id, target_node_id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = asset_id.to_string();
            let target_node_id = target_node_id.to_string();
            let (asset_path, asset_kind) = {
                let snapshot = host.borrow().service().snapshot();
                snapshot
                    .assets
                    .iter()
                    .find(|asset| asset.id == asset_id)
                    .map(|asset| (asset.path.clone(), asset.kind.clone()))
                    .unwrap_or_default()
            };
            if asset_path.is_empty() {
                push_console_entry_synced(
                    &window,
                    &host,
                    ConsoleEntry::warn("Dropped asset is no longer in the project.", "world"),
                );
                return;
            }
            if asset_kind != "Node" {
                push_console_entry_synced(
                    &window,
                    &host,
                    ConsoleEntry::warn(
                        "Only node assets can be dropped into the hierarchy.",
                        "world",
                    ),
                );
                return;
            }
            let parent = (!target_node_id.is_empty()).then_some(target_node_id);
            run_command(&host, &window, move |service| {
                match service.instantiate_node_asset(&asset_path, parent) {
                    Ok(new_node_id) => {
                        let mut result = EditorCommandResult::succeeded(
                            format!("Instantiated node asset {asset_path}."),
                            "world",
                            vec![EditorRefreshHint::World, EditorRefreshHint::Console],
                        );
                        merge_command_hints(&mut result, service.select_node(&new_node_id));
                        result
                    }
                    Err(result) => result,
                }
            });
        }
    });

    bridge.on_drop_asset_onto_viewport({
        let host = Rc::clone(host);
        let renderer = Rc::clone(renderer);
        let weak = window.as_weak();
        move |asset_id, x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = asset_id.to_string();
            let (asset_path, asset_kind) = {
                let snapshot = host.borrow().service().snapshot();
                snapshot
                    .assets
                    .iter()
                    .find(|asset| asset.id == asset_id)
                    .map(|asset| (asset.path.clone(), asset.kind.clone()))
                    .unwrap_or_default()
            };
            if asset_path.is_empty() {
                push_console_entry_synced(
                    &window,
                    &host,
                    ConsoleEntry::warn("Dropped asset is no longer in the project.", "world"),
                );
                return;
            }
            if asset_kind != "Node" {
                push_console_entry_synced(
                    &window,
                    &host,
                    ConsoleEntry::warn(
                        "Only node assets can be dropped into the viewport.",
                        "world",
                    ),
                );
                return;
            }
            let position = renderer.borrow().drop_position_at(x as f32, y as f32);
            run_command(&host, &window, move |service| {
                match service.instantiate_node_asset_at(&asset_path, None, position) {
                    Ok(new_node_id) => {
                        let mut result = EditorCommandResult::succeeded(
                            format!("Instantiated node asset {asset_path}."),
                            "world",
                            vec![EditorRefreshHint::World, EditorRefreshHint::Console],
                        );
                        merge_command_hints(&mut result, service.select_node(&new_node_id));
                        result
                    }
                    Err(result) => result,
                }
            });
        }
    });
}
