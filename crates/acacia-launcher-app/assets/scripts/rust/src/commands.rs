//! The launcher's actions: the authored action names it answers, and what each
//! one asks of the launcher state.

use std::path::PathBuf;

use acacia_launcher::presentation::notices::{Notice, NoticeAction};
use acacia_launcher::presentation::{ProjectOpen, movable_to_trash, removable_from_list};
use acacia_launcher::project::{ProjectInfo, reveal_project};
use acacia_ui_api::{
    UIActionId, UIActionPayloadData, UIEventId, UIEventPhase, UIPointerButton, UIPropertyId, UIValueData,
};
use acacia_ui_script::{UIActionEvent, arena_str};

use crate::state::{DeleteRequest, FolderTarget, LauncherState, Tab};
use crate::view::notices;

const COMMANDS: &[&str] = &[
    "tab-projects",
    "tab-settings",
    "copy-build",
    "clear-filter",
    "new-project",
    "cancel-create",
    "template",
    "package",
    "apply-root",
    "browse-root",
    "import-project",
    "create-project",
    "create-only",
    "open-editor",
    "stop-editor",
    "dismiss-opening",
    "show-log",
    "reveal",
    "copy-path",
    "locate-project",
    "remove-project",
    "trash-project",
    "project-select",
    "notice-action",
    "dismiss-notice",
];

/// Apply one UI action, a command or an edited field, to `state`.
pub(crate) fn dispatch(state: &mut LauncherState, event: &UIActionEvent) {
    if event.authored_id() == "new-project-sheet"
        && event.what() == (UIEventId::Popup, UIEventPhase::End)
        && state.controller.wizard().open
    {
        run(state, "cancel-create", None);
        return;
    }
    if event.authored_id() != "section-header"
        && event.what() == (UIEventId::Click, UIEventPhase::End)
        && matches!(
            event.payload(),
            Some(UIActionPayloadData::Pointer(pointer))
                if pointer.button == UIPointerButton::Primary
                    && pointer.click_count >= 2
                    && pointer.click_count.is_multiple_of(2)
        )
        && let Some(key) = event.item_text_key().filter(|key| !key.starts_with("header:"))
    {
        state.select(key);
        if state
            .controller
            .selection()
            .is_some_and(|project| !project.missing && project.valid && !state.editor_busy(&project.path))
        {
            run(state, "open-editor", None);
        }
        return;
    }
    match event.payload() {
        Some(UIActionPayloadData::Command(command)) => {
            if let Some(name) = COMMANDS
                .iter()
                .find(|name| command.action == UIActionId::from_name(&format!("--{name}")))
            {
                if *name == "project-select" {
                    if let Some(key) = event.item_text_key() {
                        state.select(key);
                    }
                } else {
                    run(state, name, event.item_text_key());
                }
            }
        }
        Some(UIActionPayloadData::Value(_))
            if event.what() == (UIEventId::Input, UIEventPhase::End)
                && event.subject() == UIPropertyId::TEXT.value() =>
        {
            if let Some(text) = event.text() {
                match event.authored_id() {
                    "project-name" => {
                        state.project_name = text.into();
                        state.create_error.clear();
                    }
                    "root-input" | "create-root-input" => state.project_root_input = text.into(),
                    "package-filter" => state.controller.filter_packages(text),
                    "project-filter" => state.filter_projects(text),
                    _ => return,
                }
                state.revision += 1;
            }
        }
        Some(UIActionPayloadData::Value(value)) if event.changed() == Some(UIPropertyId::VALUE) => {
            if let (Ok(UIValueData::Boolean(checked)), "create-git") = (value.data(), event.authored_id()) {
                state.controller.set_git_init(checked.get());
                state.revision += 1;
            } else if event.authored_id() == "template-radio" {
                run(state, "template", event.item_text_key());
            }
        }
        Some(UIActionPayloadData::Value(_))
            if matches!(
                event.changed(),
                Some(UIPropertyId::SELECTED_INDEX | UIPropertyId::SELECTED_KEYS)
            ) =>
        {
            let key = event
                .keys()
                .and_then(|keys| keys.into_iter().next())
                .and_then(|key| arena_str(event.arena(), key.text));
            match (event.authored_id(), key) {
                ("graphics-backend", Some(key)) => state.choose_graphics_backend(key),
                ("project-sort", Some(key)) => state.choose_sort(key),
                _ => {}
            }
        }
        _ => {}
    }
}

/// Run the command `command`, for the collection item `key` when it came from
/// one.
pub(crate) fn run(state: &mut LauncherState, command: &str, key: Option<&str>) {
    state.revision += 1;
    match command {
        "tab-projects" => state.tab = Tab::Projects,
        "tab-settings" => state.tab = Tab::Settings,
        "copy-build" => {
            state.clipboard = Some(build_text(state));
            state.status = "Copied build info".into();
        }
        "clear-filter" => state.filter_projects(""),
        "new-project" => {
            state.project_name.clear();
            state.create_error.clear();
            state.project_root_input = state.controller.project_root().display().to_string();
            state.status = match state.controller.start_create() {
                Ok(()) => "Choose packages for a new project".into(),
                Err(error) => format!("Default template failed to load: {error}"),
            };
        }
        "cancel-create" => {
            state.controller.cancel_create();
            state.create_error.clear();
            state.status = "Create canceled".into();
        }
        "template" => {
            if let Some(key) = key {
                state.status = match state.controller.apply_template(key) {
                    Ok(()) => format!("Applied {key} template"),
                    Err(error) => format!("Template failed: {error}"),
                };
            }
        }
        "package" => {
            if let Some(key) = key
                && let Some(row) = state.controller.wizard().rows().iter().find(|row| row.id == key)
            {
                let enabled = !row.requested;
                state.status = if state.controller.toggle_package(key, enabled) {
                    format!("{} {key}", if enabled { "Selected" } else { "Removed" })
                } else {
                    "Package cannot be changed".into()
                };
            }
        }
        "apply-root" => state.apply_root(PathBuf::from(&state.project_root_input)),
        "browse-root" => state.request_folder(FolderTarget::Root),
        "import-project" => state.request_folder(FolderTarget::Import),
        "create-project" => create(state, true),
        "create-only" => create(state, false),
        "open-editor" => state.status = open_selection(state),
        "notice-action" => {
            let action = key.and_then(|key| shown_notice(state, key)?.action);
            match action {
                Some(NoticeAction::Reveal { path, .. }) => {
                    state.status = match reveal_project(&path) {
                        Ok(()) => format!("Revealed {}", path.display()),
                        Err(error) => format!("Reveal failed: {error}"),
                    };
                    state.refresh_window();
                }
                Some(NoticeAction::OpenSettings) => state.tab = Tab::Settings,
                None => {}
            }
        }
        "dismiss-notice" => match key.and_then(|key| key.strip_prefix("notice:")) {
            Some(told) => {
                if let Ok(told) = told.parse() {
                    state.dismiss_notice(told);
                }
            }
            None if key == Some("project") => {
                if let Some(path) = selected_path(state) {
                    state.forget_project_notice(&path);
                }
            }
            None => {}
        },
        "stop-editor" => {
            if let Some(path) = selected_path(state) {
                state.status = if state.controller.stop_editor(&path) {
                    "Stopping the editor...".into()
                } else {
                    "This editor was not started here and cannot be stopped from here".into()
                };
            }
        }
        "dismiss-opening" => {
            if let Some(path) = selected_path(state) {
                state.controller.dismiss(&path);
            }
        }
        "show-log" => {
            if let Some(path) = selected_path(state) {
                state.status = match state.controller.reveal_startup_log(&path) {
                    Ok(()) => "Revealed the editor log".into(),
                    Err(error) => format!("Reveal failed: {error}"),
                };
            }
        }
        "reveal" => {
            state.status = match state.controller.reveal(state.controller.selected_index()) {
                Ok(()) => "Revealed project".into(),
                Err(error) => format!("Reveal failed: {error}"),
            };
            state.refresh_window();
        }
        "copy-path" => {
            if let Some(project) = state.controller.selection() {
                state.clipboard = Some(project.path.display().to_string());
                state.status = "Copied project path".into();
            }
        }
        "locate-project" => {
            if let Some(project) = state.controller.selection().filter(|project| project.missing) {
                let old = project.path.clone();
                state.request_folder(FolderTarget::Relocate(old));
                state.present_projects();
            }
        }
        // The open dialog answers for the project it names. Neither removal
        // goes ahead while an editor has the project.
        "delete-project" if !state.delete_open => {
            if let Some(project) = state
                .controller
                .selection()
                .filter(|project| !state.editor_busy(&project.path))
            {
                let remove = removable_from_list(project.external, project.missing);
                let trash = movable_to_trash(project.missing);
                if remove || trash {
                    state.delete_request = Some(DeleteRequest {
                        path: project.path.clone(),
                        name: project.name.clone(),
                        message: match (remove, trash) {
                            (true, true) => format!(
                                "Delete {}?\n\nMove its folder to the Trash, or remove it from the \
                                 list and keep the folder:\n{}",
                                project.name,
                                project.path.display()
                            ),
                            (false, true) => delete_message(project, true),
                            (true, false) | (false, false) => delete_message(project, false),
                        },
                        remove,
                        trash,
                    });
                    state.delete_open = true;
                }
            }
            state.present_projects();
        }
        "remove-project" | "trash-project" if !state.delete_open => {
            let trash = command == "trash-project";
            if let Some(project) = state.controller.selection().filter(|project| {
                let allowed = if trash {
                    movable_to_trash(project.missing)
                } else {
                    removable_from_list(project.external, project.missing)
                };
                allowed && !state.editor_busy(&project.path)
            }) {
                state.delete_request = Some(DeleteRequest {
                    path: project.path.clone(),
                    name: project.name.clone(),
                    message: delete_message(project, trash),
                    remove: !trash,
                    trash,
                });
                state.delete_open = true;
            }
            state.present_projects();
        }
        _ => {}
    }
}

/// The notice whose row is keyed `key`, across the top or on the selected
/// project.
fn shown_notice(state: &LauncherState, key: &str) -> Option<Notice> {
    notices::global(state)
        .into_iter()
        .chain(notices::for_selection(state))
        .find(|(shown, _)| shown == key)
        .map(|(_, notice)| notice)
}

/// Create the project the sheet describes, and open it when `open` says
/// to: the new project is the selection, so it is the one that opens.
fn create(state: &mut LauncherState, open: bool) {
    match state.controller.create(&state.project_name) {
        Ok(project) => {
            state.project_name.clear();
            state.create_error.clear();
            let created = format!("Created {}", project.name);
            let opened = if open { open_selection(state) } else { String::new() };
            state.status = if opened.is_empty() {
                created
            } else {
                format!("{created}. {opened}")
            };
        }
        Err(error) => {
            state.create_error = format!("Create failed: {error}");
            state.status = state.create_error.clone();
        }
    }
}

/// Open the selected project in the editor, and say how that went. What was
/// said about it before goes with the new start.
fn open_selection(state: &mut LauncherState) -> String {
    if let Some(blocked) = &state.open_blocked {
        return blocked.clone();
    }
    if let Some(path) = selected_path(state) {
        state.forget_project_notice(&path);
    }
    let status = match state.controller.open(state.controller.selected_index()) {
        Ok(ProjectOpen::Opening) => "Opening project in editor...".into(),
        Ok(ProjectOpen::AlreadyOpen) => "Already open in editor".into(),
        // Its panel says why.
        Ok(ProjectOpen::NotStarted(_)) => String::new(),
        Err(error) => format!("Open failed: {error}"),
    };
    state.refresh_window();
    status
}

fn selected_path(state: &LauncherState) -> Option<PathBuf> {
    state.controller.selection().map(|project| project.path.clone())
}

/// What the removal the dialog asks about does: Move to Trash moves the
/// folder to the Trash and drops the entry with it, and Remove from List
/// drops only the launcher's entry.
fn delete_message(project: &ProjectInfo, trash: bool) -> String {
    let (name, path) = (&project.name, project.path.display());
    if trash {
        format!(
            "Move {name} to Trash?\n\nIts folder moves to the Trash and the project leaves the \
             list:\n{path}"
        )
    } else if project.missing {
        format!(
            "Remove {name} from the list?\n\nIts folder is missing, so only its entry in the \
             list goes:\n{path}"
        )
    } else {
        format!("Remove {name} from the list?\n\nIts folder stays where it is:\n{path}")
    }
}

/// The engine build as one line for a bug report: version, full commit and
/// whether the tree was dirty.
fn build_text(state: &LauncherState) -> String {
    let engine = &state.engine;
    let dirty = if engine.is_dirty() { ", dirty" } else { "" };
    format!("Acacia {} ({}{dirty})", engine.version(), engine.commit())
}
