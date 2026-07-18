use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorRefreshHint;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::super::command_helpers::run_command;
use super::super::project_paths::project_relative_path;
use super::super::surface_sync::sync_hints_surfaces;

pub(super) fn wire_asset_browser_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    project_root: &Rc<PathBuf>,
) {
    let bridge = window.global::<crate::EditorActions>();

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
