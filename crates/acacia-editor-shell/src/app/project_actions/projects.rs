use std::path::PathBuf;

use acacia_editor_host::project_window::workflow::ProjectUpdate;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::super::action_surface::ActionSurface;
use super::super::console::sync_console;
use super::super::recent_projects::refresh_recent_project_rows;
use super::super::ActionContext;

pub(super) fn wire_project_file_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let actions = surface.global::<crate::EditorActions>();

    // File > Open Project. Picks a directory, validates+records it through the
    // host, then opens it in a NEW editor window (the shell is structurally
    // single-project, so this window stays open -- there is no save prompt, the
    // current document is untouched). A non-project pick is reported via a native
    // info dialog. Refreshes the Recent Projects rows on success.
    actions.on_file_open_project({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Some(picked) = rfd::FileDialog::new().pick_folder() else {
                return;
            };
            let update = context
                .project_windows()
                .open_from_picker(&mut context.session().borrow_mut(), &picked);
            present_project_update(&context, &window, update);
        }
    });

    // File > New Project... opens the in-editor modal overlay. Seeds the location
    // to the folder containing the current project (so a sibling project lands
    // next to it) and clears the name / error / template back to defaults, then
    // raises the dialog. The actual scaffolding happens on Confirm.
    actions.on_file_new_project({
        let weak = window.as_weak();
        let context = context.clone();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            context.project_windows().draft.borrow_mut().begin(
                context.project_root().as_deref(),
                std::env::current_dir().unwrap_or_default(),
            );
            sync_draft(&context, &window);
        }
    });

    actions.on_new_project_edit({
        let context = context.clone();
        let weak = window.as_weak();
        move |field, value| {
            context
                .project_windows()
                .draft
                .borrow_mut()
                .edit(field.as_str(), value.as_str());
            if let Some(window) = weak.upgrade() {
                sync_draft(&context, &window);
            }
        }
    });
    actions.on_new_project_browse_location({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let current = PathBuf::from(&context.project_windows().draft.borrow().location);
            let mut dialog = rfd::FileDialog::new();
            if current.is_dir() {
                dialog = dialog.set_directory(current);
            }
            if let Some(picked) = dialog.pick_folder() {
                context
                    .project_windows()
                    .draft
                    .borrow_mut()
                    .edit("location", &picked.display().to_string());
                sync_draft(&context, &window);
            }
        }
    });
    actions.on_new_project_cancel({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            context.project_windows().draft.borrow_mut().cancel();
            if let Some(window) = weak.upgrade() {
                sync_draft(&context, &window);
            }
        }
    });
    actions.on_new_project_confirm({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let update = context
                .project_windows()
                .confirm_draft(&mut context.session().borrow_mut());
            sync_draft(&context, &window);
            present_project_update(&context, &window, update);
        }
    });

    // File > Recent Projects > <entry>. Re-validates the recorded path (a recents
    // entry can go stale if the project moved); a now-invalid entry is reported
    // and pruned. Re-opening the project already open is a no-op info line.
    // Otherwise records the open and spawns a new editor window like Open Project.
    actions.on_file_open_recent_project({
        let context = context.clone();
        let weak = window.as_weak();
        move |path| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let path = PathBuf::from(path.to_string());
            let update = context.project_windows().open_recent(
                &mut context.session().borrow_mut(),
                &path,
                context.project_root().as_deref(),
            );
            present_project_update(&context, &window, update);
        }
    });

    // File > Clear Recent Projects. Empties the persisted list and refreshes the
    // menu rows.
    actions.on_file_clear_recent_projects({
        let weak = window.as_weak();
        let context = context.clone();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if let Err(err) = context.session().borrow().clear_recent_projects() {
                eprintln!("acacia-editor-shell: clearing recents failed: {err}");
            }
            refresh_recent_project_rows(
                &window,
                context.ui().floating_windows(),
                &context.session().borrow(),
            );
        }
    });
}

fn present_project_update(context: &ActionContext, window: &MainWindow, update: ProjectUpdate) {
    if let Some(notice) = update.notice {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Info)
            .set_title(notice.title)
            .set_description(notice.message)
            .set_buttons(rfd::MessageButtons::Ok)
            .show();
    }
    sync_console(window, context.session(), context.ui().floating_windows());
    if update.refresh_recents {
        refresh_recent_project_rows(
            window,
            context.ui().floating_windows(),
            &context.session().borrow(),
        );
    }
}

fn sync_draft(context: &ActionContext, window: &MainWindow) {
    let draft = context.project_windows().draft.borrow();
    let bridge = window.global::<EditorBridge>();
    bridge.set_new_project_dialog_open(draft.open);
    bridge.set_new_project_name(draft.name.as_str().into());
    bridge.set_new_project_location(draft.location.as_str().into());
    bridge.set_new_project_template(draft.template.as_str().into());
    bridge.set_new_project_error(draft.error.as_str().into());
}
