use acacia_editor::state::NodeDimension;
use acacia_editor_host::document_workflow::DocumentIntent;
use acacia_editor_host::notifications::EditorNotification;
use slint::{ComponentHandle, SharedString};

use crate::EditorBridge;

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::project_paths::save_world_as_filename_seed;
use super::super::viewport_input::sync_active_tool_projection;
use super::super::world_lifecycle::run_document_transition;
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
            let notification = EditorNotification::world_saved(&result);
            context
                .ui()
                .toasts()
                .push(&window, notification.kind, notification.message);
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
            let Some(root_dimension) = NodeDimension::from_serialized_key(&kind) else {
                window
                    .global::<EditorBridge>()
                    .set_viewport_status(SharedString::from(format!(
                        "New World failed: unknown root kind '{kind}'"
                    )));
                return;
            };
            run_document_transition(&context, &window, DocumentIntent::New(root_dimension));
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
            run_document_transition(&context, &window, DocumentIntent::Open);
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
            let Some(root) = context.project_root() else {
                return;
            };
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
            run_document_transition(&context, &window, DocumentIntent::Close);
        }
    });
}
