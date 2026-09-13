use std::path::PathBuf;

use acacia_editor::recent::RecentProjectStatus;
use acacia_editor_host::project_window::ProjectWindowError;
use slint::{ComponentHandle, SharedString};

use crate::{new_project, EditorBridge};

use super::super::action_surface::ActionSurface;
use super::super::console::{push_console_error, push_console_info};
use super::super::project_paths::default_new_project_location;
use super::super::recent_projects::refresh_recent_project_rows;
use super::super::template_presets::default_new_project_template_id;
use super::super::ActionContext;
use acacia_editor::project_paths::project_path_matches_current;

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
            let result = match context
                .project_windows()
                .open(&context.session().borrow(), &picked)
            {
                Ok(result) => result,
                Err(ProjectWindowError::Project(err)) => {
                    rfd::MessageDialog::new()
                        .set_level(rfd::MessageLevel::Info)
                        .set_title("Open Project")
                        .set_description(format!(
                            "Not an Acacia project: {}\n\n{err}",
                            picked.display()
                        ))
                        .set_buttons(rfd::MessageButtons::Ok)
                        .show();
                    return;
                }
                Err(ProjectWindowError::Spawn { source, .. }) => {
                    push_console_error(
                        &window,
                        context.session(),
                        context.ui().floating_windows(),
                        format!("Failed to open a new editor window: {source}"),
                        "project",
                    );
                    refresh_recent_project_rows(
                        &window,
                        context.ui().floating_windows(),
                        &context.session().borrow(),
                    );
                    return;
                }
            };
            let opened_name = result
                .project
                .as_ref()
                .map(|entry| entry.name.clone())
                .unwrap_or_else(|| picked.display().to_string());
            push_console_info(
                &window,
                context.session(),
                context.ui().floating_windows(),
                format!("Opened {opened_name} in a new editor window."),
                "project",
            );
            refresh_recent_project_rows(
                &window,
                context.ui().floating_windows(),
                &context.session().borrow(),
            );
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
            let bridge = window.global::<EditorBridge>();
            bridge.set_new_project_name(SharedString::from(""));
            bridge.set_new_project_location(SharedString::from(
                default_new_project_location(context.project_root().as_path())
                    .display()
                    .to_string(),
            ));
            bridge.set_new_project_template(SharedString::from(default_new_project_template_id()));
            bridge.set_new_project_error(SharedString::from(""));
            bridge.set_new_project_dialog_open(true);
        }
    });

    // Browse... in the New Project dialog. Opens the native folder picker for the
    // parent location and writes the pick back into the dialog field. The dialog
    // is a root overlay (not a PopupWindow), so the native picker stealing focus
    // does not close it. A cancelled pick leaves the field untouched.
    actions.on_new_project_browse_location({
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let mut dialog = rfd::FileDialog::new();
            let current = bridge.get_new_project_location().to_string();
            let current_path = PathBuf::from(&current);
            if current_path.is_dir() {
                dialog = dialog.set_directory(&current_path);
            }
            if let Some(picked) = dialog.pick_folder() {
                bridge.set_new_project_location(SharedString::from(picked.display().to_string()));
            }
        }
    });

    // Cancel: dismiss the dialog without scaffolding.
    actions.on_new_project_cancel({
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                window
                    .global::<EditorBridge>()
                    .set_new_project_dialog_open(false);
            }
        }
    });

    // Create: validate the request, scaffold (synchronously on the UI thread --
    // a project is ~35 small file writes, fast enough not to warrant a worker
    // thread), record it in recents, then open it in a new editor process exactly
    // like Open Project. A validation or scaffold failure sets the inline error
    // text and leaves the dialog open so the user can correct it.
    actions.on_new_project_confirm({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let name = bridge.get_new_project_name().to_string();
            let location = bridge.get_new_project_location().to_string();
            let template_id = bridge.get_new_project_template().to_string();
            if template_id.is_empty() {
                bridge.set_new_project_error(SharedString::from("Choose a project template."));
                return;
            }

            let validated = match new_project::validate_new_project(&name, &location) {
                Ok(validated) => validated,
                Err(message) => {
                    bridge.set_new_project_error(SharedString::from(message));
                    return;
                }
            };

            let result = match context.project_windows().create(
                &context.session().borrow(),
                &validated.project_dir,
                Some(template_id),
            ) {
                Ok(result) => result,
                Err(ProjectWindowError::Project(err)) => {
                    bridge.set_new_project_error(SharedString::from(format!(
                        "Could not create the project:\n{err}"
                    )));
                    return;
                }
                Err(ProjectWindowError::Spawn { source, .. }) => {
                    bridge.set_new_project_error(SharedString::from(""));
                    bridge.set_new_project_dialog_open(false);
                    push_console_error(
                        &window,
                        context.session(),
                        context.ui().floating_windows(),
                        format!("Failed to open the new project in a new editor window: {source}"),
                        "project",
                    );
                    refresh_recent_project_rows(
                        &window,
                        context.ui().floating_windows(),
                        &context.session().borrow(),
                    );
                    return;
                }
            };

            let created_name = result
                .project
                .as_ref()
                .map(|entry| entry.name.clone())
                .unwrap_or(validated.name);

            // Scaffolding and the sibling-window launch succeeded.
            bridge.set_new_project_error(SharedString::from(""));
            bridge.set_new_project_dialog_open(false);

            push_console_info(
                &window,
                context.session(),
                context.ui().floating_windows(),
                format!("Created {created_name} and opened it in a new editor window."),
                "project",
            );
            refresh_recent_project_rows(
                &window,
                context.ui().floating_windows(),
                &context.session().borrow(),
            );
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
            if context.session().borrow().validate_recent_project(&path)
                != RecentProjectStatus::Valid
            {
                rfd::MessageDialog::new()
                    .set_level(rfd::MessageLevel::Info)
                    .set_title("Open Recent Project")
                    .set_description(format!(
                        "This project is no longer available:\n{}\n\nIt has been removed from \
                         Recent Projects.",
                        path.display()
                    ))
                    .set_buttons(rfd::MessageButtons::Ok)
                    .show();
                if let Err(err) = context.session().borrow().prune_recent_projects() {
                    eprintln!("acacia-editor-shell: pruning recents failed: {err}");
                }
                refresh_recent_project_rows(
                    &window,
                    context.ui().floating_windows(),
                    &context.session().borrow(),
                );
                return;
            }
            if project_path_matches_current(&path, context.project_root().as_path()) {
                push_console_info(
                    &window,
                    context.session(),
                    context.ui().floating_windows(),
                    "Project is already open.".to_string(),
                    "project",
                );
                return;
            }
            let opened_name = match context
                .project_windows()
                .open(&context.session().borrow(), &path)
            {
                Ok(result) => result
                    .project
                    .as_ref()
                    .map(|entry| entry.name.clone())
                    .unwrap_or_else(|| path.display().to_string()),
                Err(ProjectWindowError::Project(err)) => {
                    // Validation passed above, so a failure here is unexpected;
                    // report it and bail rather than spawning a doomed window.
                    push_console_error(
                        &window,
                        context.session(),
                        context.ui().floating_windows(),
                        format!("Could not open recent project: {err}"),
                        "project",
                    );
                    refresh_recent_project_rows(
                        &window,
                        context.ui().floating_windows(),
                        &context.session().borrow(),
                    );
                    return;
                }
                Err(ProjectWindowError::Spawn { source, .. }) => {
                    push_console_error(
                        &window,
                        context.session(),
                        context.ui().floating_windows(),
                        format!("Failed to open a new editor window: {source}"),
                        "project",
                    );
                    refresh_recent_project_rows(
                        &window,
                        context.ui().floating_windows(),
                        &context.session().borrow(),
                    );
                    return;
                }
            };
            push_console_info(
                &window,
                context.session(),
                context.ui().floating_windows(),
                format!("Opened {opened_name} in a new editor window."),
                "project",
            );
            refresh_recent_project_rows(
                &window,
                context.ui().floating_windows(),
                &context.session().borrow(),
            );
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
