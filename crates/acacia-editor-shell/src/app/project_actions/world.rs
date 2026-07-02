use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorCommandStatus;
use acacia_editor::state::NodeDimension;
use slint::{ComponentHandle, SharedString};

use crate::{EditorBridge, MainWindow};

use super::super::command_helpers::run_command;
use super::super::console::push_console_error;
use super::super::project_capabilities::{can_create_world_dimension, dimension_title};
use super::super::project_paths::{
    project_relative_path, save_world_as_filename_seed, world_open_argument,
};
use super::super::toast::{push_toast, ToastKind};
use super::super::world_lifecycle::confirm_discard_unsaved_world;

pub(super) fn wire_world_file_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    project_root: &Rc<PathBuf>,
) {
    let bridge = window.global::<crate::EditorActions>();

    bridge.on_undo({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| service.undo());
        }
    });

    bridge.on_redo({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| service.redo());
        }
    });

    bridge.on_save_world({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let result = run_command(&host, &window, |service| service.save_world());
            // Ctrl+S previously completed (or failed) with no confirmation
            // surface at all beyond the console (buried) and the viewport
            // caption (swallowed while a selection is active) -- see finding
            // E16/X1.
            if result.status == EditorCommandStatus::Failed {
                push_toast(
                    &window,
                    ToastKind::Error,
                    format!("Save failed: {}", result.message),
                );
            } else {
                push_toast(&window, ToastKind::Info, "World saved");
            }
        }
    });

    // File > New World > {3D, 2D, General}. The chosen kind fixes the new file's
    // root dimension. An unrecognized token is a hard editor error: it must not
    // fall back to a different root kind.
    bridge.on_file_new_world_kind({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |kind| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !confirm_discard_unsaved_world(&host, &window) {
                return;
            }
            let Some(root_dimension) = NodeDimension::from_serialized_key(&kind) else {
                window
                    .global::<EditorBridge>()
                    .set_viewport_status(SharedString::from(format!(
                        "New World failed: unknown root kind '{kind}'"
                    )));
                return;
            };
            if !can_create_world_dimension(&window.global::<EditorBridge>(), root_dimension) {
                window
                    .global::<EditorBridge>()
                    .set_viewport_status(SharedString::from(format!(
                        "New World failed: project packages do not enable {} worlds.",
                        dimension_title(root_dimension)
                    )));
                return;
            }
            run_command(&host, &window, move |service| {
                service.new_world_with_root(None, root_dimension)
            });
        }
    });

    // File > Open World. Prompts to save, then opens a project-rooted file picker.
    // The pick is rebased to a project-relative path; an outside-project pick is
    // rejected up front with a console error (worlds must live under the project).
    bridge.on_file_open_world({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let project_root = Rc::clone(project_root);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !confirm_discard_unsaved_world(&host, &window) {
                return;
            }
            let root = Rc::clone(&project_root);
            let Some(picked) = rfd::FileDialog::new()
                .set_directory(root.as_path())
                .pick_file()
            else {
                return;
            };
            let rel = match world_open_argument(&root, &picked) {
                Ok(rel) => rel,
                Err(message) => {
                    push_console_error(&window, &host, message, "project");
                    return;
                }
            };
            run_command(&host, &window, move |service| service.open_world(&rel));
        }
    });

    // File > Save World As. Opens a project-rooted save dialog seeded with the
    // current document's file name, rebases the chosen path, and repoints + saves
    // the document there. Outside-project picks fall through to an absolute path
    // so `save_world_as` reports the rejection via the console.
    bridge.on_file_save_world_as({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let project_root = Rc::clone(project_root);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let root = Rc::clone(&project_root);
            let seed = save_world_as_filename_seed(host.borrow().service().world_document_path());
            let Some(picked) = rfd::FileDialog::new()
                .set_directory(root.as_path())
                .set_file_name(&seed)
                .save_file()
            else {
                return;
            };
            let arg = project_relative_path(&root, &picked)
                .unwrap_or_else(|| picked.to_string_lossy().into_owned());
            run_command(&host, &window, move |service| service.save_world_as(&arg));
        }
    });

    // File > Close World. Prompts to save, then drops the active world document.
    // The World refresh hint rebuilds the (now empty) viewport.
    bridge.on_file_close_world({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !confirm_discard_unsaved_world(&host, &window) {
                return;
            }
            run_command(&host, &window, |service| service.close_world_document());
        }
    });
}
