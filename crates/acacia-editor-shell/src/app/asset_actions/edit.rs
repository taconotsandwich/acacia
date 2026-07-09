use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::state::ConsoleEntry;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::super::command_helpers::{parse_labels, run_command};
use super::super::console::{push_console_entry_synced, push_console_info};
use super::super::project_paths::{project_relative_path, selected_asset_paths};

pub(super) fn wire_asset_edit_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    project_root: &Rc<PathBuf>,
) {
    let bridge = window.global::<EditorBridge>();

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
}
