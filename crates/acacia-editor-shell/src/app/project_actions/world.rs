use acacia_editor::session::EditorCommandStatus;
use acacia_editor::state::NodeDimension;
use slint::{ComponentHandle, SharedString};

use crate::EditorBridge;

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::console::push_console_error;
use super::super::project_capabilities::{can_create_world_dimension, dimension_title};
use super::super::project_paths::{save_world_as_filename_seed, world_open_argument};
use super::super::toast::ToastKind;
use super::super::viewport_input::sync_active_tool_projection;
use super::super::world_lifecycle::confirm_discard_unsaved_world;
use super::super::{ActionContext, VIEWPORT_SINGLE_FRAME_REQUEST};
use acacia_editor::project_paths::project_relative_path;

pub(super) fn wire_world_file_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let bridge = surface.global::<crate::EditorActions>();

    bridge.on_undo({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| session.undo());
            sync_active_tool_projection(
                context.session(),
                &window,
                context.render(),
                context.ui().floating_windows(),
            );
            context
                .render()
                .request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    bridge.on_redo({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| session.redo());
            sync_active_tool_projection(
                context.session(),
                &window,
                context.render(),
                context.ui().floating_windows(),
            );
            context
                .render()
                .request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    bridge.on_save_world({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let result = run_command(&context, &window, |session| session.save_world());
            // Ctrl+S previously completed (or failed) with no confirmation
            // surface at all beyond the console (buried) and the viewport
            // caption (swallowed while a selection is active) -- see finding
            // E16/X1.
            if result.status == EditorCommandStatus::Failed {
                context.ui().toasts().push(
                    &window,
                    ToastKind::Error,
                    format!("Save failed: {}", result.message),
                );
            } else {
                context
                    .ui()
                    .toasts()
                    .push(&window, ToastKind::Info, "World saved");
            }
        }
    });

    // File > New World > {3D, 2D, General}. The chosen kind fixes the new file's
    // root dimension. An unrecognized token is a hard editor error: it must not
    // fall back to a different root kind.
    bridge.on_file_new_world_kind({
        let context = context.clone();
        let weak = window.as_weak();
        move |kind| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !confirm_discard_unsaved_world(&context, &window) {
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
            run_command(&context, &window, move |session| {
                session.new_world_with_root(None, root_dimension)
            });
        }
    });

    // File > Open World. Prompts to save, then opens a project-rooted file picker.
    // The pick is rebased to a project-relative path; an outside-project pick is
    // rejected up front with a console error (worlds must live under the project).
    bridge.on_file_open_world({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !confirm_discard_unsaved_world(&context, &window) {
                return;
            }
            let root = context.project_root();
            let Some(picked) = rfd::FileDialog::new()
                .set_directory(root.as_path())
                .pick_file()
            else {
                return;
            };
            let rel = match world_open_argument(root.as_path(), &picked) {
                Ok(rel) => rel,
                Err(message) => {
                    push_console_error(
                        &window,
                        context.session(),
                        context.ui().floating_windows(),
                        message,
                        "project",
                    );
                    return;
                }
            };
            run_command(&context, &window, move |session| session.open_world(&rel));
        }
    });

    // File > Save World As. Opens a project-rooted save dialog seeded with the
    // current document's file name, rebases the chosen path, and repoints + saves
    // the document there. Outside-project picks fall through to an absolute path
    // so `save_world_as` reports the rejection via the console.
    bridge.on_file_save_world_as({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let root = context.project_root();
            let seed =
                save_world_as_filename_seed(context.session().borrow().world_document_path());
            let Some(picked) = rfd::FileDialog::new()
                .set_directory(root.as_path())
                .set_file_name(&seed)
                .save_file()
            else {
                return;
            };
            let arg = project_relative_path(root.as_path(), &picked)
                .unwrap_or_else(|| picked.to_string_lossy().into_owned());
            run_command(&context, &window, move |session| {
                session.save_world_as(&arg)
            });
        }
    });

    // File > Close World. Prompts to save, then drops the active world document.
    // The World refresh hint rebuilds the (now empty) viewport.
    bridge.on_file_close_world({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !confirm_discard_unsaved_world(&context, &window) {
                return;
            }
            run_command(&context, &window, |session| session.close_world_document());
        }
    });
}
