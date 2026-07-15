use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use acacia_engine_packages::EditorPackageBuildManifest;
use acacia_launcher::{
    active_session_pid, create_project, current_editor_package_manifest, default_template_id,
    delete_project, launch_project, package_options_for_selection_with_editor_manifest,
    packages_for_template, register_project, reveal_project, scan_projects_with_editor_manifest,
    set_project_root, slug_from_project_name, template_presets, unregister_project, LauncherConfig,
    LauncherStore, ProjectInfo, ProjectPackageInfo, SystemTrash,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

slint::include_modules!();

mod wheel_scroll;

use wheel_scroll::install_wheel_scroll_hook;

struct LauncherUiState {
    store: LauncherStore,
    config: LauncherConfig,
    editor_manifest: Option<EditorPackageBuildManifest>,
    projects: Vec<ProjectInfo>,
    create_packages: BTreeSet<String>,
    create_package_options: Vec<ProjectPackageInfo>,
    create_filter: String,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args_os().skip(1).any(|arg| is_help(&arg)) {
        print!(
            "\
Usage:
  acacia-launcher

Open the Acacia project launcher. This is the product's front door: pick or
create a project here to open it in the editor.
"
        );
        return Ok(());
    }

    let store = LauncherStore::default()?;
    let config = store.load_config()?;
    let editor_manifest = current_editor_package_manifest().unwrap_or(None);
    let state = Rc::new(RefCell::new(LauncherUiState {
        store,
        config,
        editor_manifest,
        projects: Vec::new(),
        create_packages: BTreeSet::new(),
        create_package_options: Vec::new(),
        create_filter: String::new(),
    }));

    let window = AppWindow::new()?;
    install_wheel_scroll_hook(window.window());
    seed_template_presets(&window);
    bind_callbacks(&window, state.clone());
    refresh_window(&window, state.clone(), "Ready");
    window.run()?;
    Ok(())
}

fn is_help(arg: &std::ffi::OsStr) -> bool {
    matches!(arg.to_str(), Some("--help" | "-h"))
}

/// Seed the New Project wizard's template buttons from the bundled editor
/// build profiles' `[template]` metadata (`acacia_launcher::template_presets`).
/// The preset list is static engine data, not launcher state, so it is seeded
/// once at startup rather than each time the wizard opens.
fn seed_template_presets(window: &AppWindow) {
    let rows = template_presets()
        .map(|presets| {
            presets
                .into_iter()
                .map(|(id, label)| TemplatePresetRow {
                    id: id.into(),
                    label: label.into(),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|err| {
            eprintln!("acacia-launcher: loading bundled template presets failed: {err}");
            Vec::new()
        });
    window.set_template_presets(ModelRc::new(VecModel::from(rows)));
}

fn bind_callbacks(window: &AppWindow, state: Rc<RefCell<LauncherUiState>>) {
    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_refresh(move || {
        if let Some(window) = weak.upgrade() {
            refresh_window(&window, callback_state.clone(), "Projects refreshed");
        }
    });

    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_select_project(move |index| {
        if let Some(window) = weak.upgrade() {
            select_project(&window, callback_state.clone(), index);
        }
    });

    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_apply_project_root(move |path| {
        let message = {
            let mut state = callback_state.borrow_mut();
            let store = state.store.clone();
            match set_project_root(&store, &mut state.config, PathBuf::from(path.as_str())) {
                Ok(()) => "Project root updated".to_string(),
                Err(err) => format!("Project root failed: {err}"),
            }
        };
        if let Some(window) = weak.upgrade() {
            refresh_window(&window, callback_state.clone(), message);
        }
    });

    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_browse_project_root(move || {
        let picked = {
            let state = callback_state.borrow();
            pick_folder_near(&state.config.project_root)
        };
        let message = match picked {
            Some(path) => {
                let mut state = callback_state.borrow_mut();
                let store = state.store.clone();
                match set_project_root(&store, &mut state.config, path) {
                    Ok(()) => "Project root updated".to_string(),
                    Err(err) => format!("Project root failed: {err}"),
                }
            }
            None => "Project root browse canceled".to_string(),
        };
        if let Some(window) = weak.upgrade() {
            refresh_window(&window, callback_state.clone(), message);
        }
    });

    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_preview_project_name(move |name| {
        let preview = preview_project_path(&callback_state.borrow(), name.as_str());
        if let Some(window) = weak.upgrade() {
            window.set_new_project_preview(preview.into());
        }
    });

    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_start_create_project(move || {
        let (rows, project_root, status, selected_template) = {
            let mut state = callback_state.borrow_mut();
            // Seed the wizard with the default template's packages instead of
            // clearing the selection: an untouched wizard used to scaffold
            // with `[engine.packages] enabled = []` while the scaffold still
            // seeded a 3D startup world (Camera3D + DirectionalLight3D), so a
            // project created without ever clicking a template button opened
            // with missing-component-descriptor warnings (the "Default (3D)"
            // button looked selected but was display-only until clicked).
            // `selected_template` is the id only when its packages actually
            // loaded, so the matching chip shows active for what was applied
            // and stays inert (empty id) if the default template failed.
            let (status, selected_template) = match default_template_id()
                .and_then(|id| packages_for_template(&id).map(|packages| (id, packages)))
            {
                Ok((id, packages)) => {
                    state.create_packages = packages.into_iter().collect();
                    ("Choose packages for a new project".to_string(), id)
                }
                Err(err) => {
                    state.create_packages.clear();
                    (
                        format!("Default template failed to load: {err}"),
                        String::new(),
                    )
                }
            };
            state.create_filter.clear();
            refresh_create_package_options(&mut state);
            let rows = build_create_package_rows(&state);
            (
                rows,
                state.config.project_root.display().to_string(),
                status,
                selected_template,
            )
        };
        if let Some(window) = weak.upgrade() {
            window.set_create_mode(true);
            window.set_new_project_name(SharedString::new());
            window.set_create_error(SharedString::new());
            window.set_new_project_preview(SharedString::new());
            window.set_project_root_input(project_root.into());
            window.set_package_filter(SharedString::new());
            window.set_create_package_rows(ModelRc::new(VecModel::from(rows)));
            window.set_selected_template_id(selected_template.into());
            window.set_status_message(status.into());
        }
    });

    let weak = window.as_weak();
    window.on_cancel_create_project(move || {
        if let Some(window) = weak.upgrade() {
            window.set_create_mode(false);
            window.set_new_project_name(SharedString::new());
            window.set_create_error(SharedString::new());
            window.set_status_message("Create canceled".into());
        }
    });

    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_toggle_create_package(move |index, enabled| {
        let (rows, message) = {
            let mut state = callback_state.borrow_mut();
            let package_id = state
                .create_package_options
                .get(index as usize)
                .filter(|package| package.editable)
                .map(|package| package.id.clone());
            let message = match package_id {
                Some(package_id) => {
                    if enabled {
                        state.create_packages.insert(package_id.clone());
                        format!("Selected {package_id}")
                    } else {
                        state.create_packages.remove(&package_id);
                        format!("Removed {package_id}")
                    }
                }
                None => "Package cannot be changed".to_string(),
            };
            refresh_create_package_options(&mut state);
            let rows = build_create_package_rows(&state);
            (rows, message)
        };
        if let Some(window) = weak.upgrade() {
            window.set_create_package_rows(ModelRc::new(VecModel::from(rows)));
            window.set_status_message(message.into());
        }
    });

    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_apply_template_preset(move |id| {
        let (rows, message, applied) = {
            let mut state = callback_state.borrow_mut();
            match packages_for_template(id.as_str()) {
                Ok(packages) => {
                    state.create_packages = packages.into_iter().collect();
                    refresh_create_package_options(&mut state);
                    (
                        build_create_package_rows(&state),
                        format!("Applied {id} template"),
                        true,
                    )
                }
                Err(err) => {
                    // Leave the current selection untouched; only the wizard's
                    // status line reports the failure.
                    (
                        build_create_package_rows(&state),
                        format!("Template failed: {err}"),
                        false,
                    )
                }
            }
        };
        if let Some(window) = weak.upgrade() {
            window.set_create_package_rows(ModelRc::new(VecModel::from(rows)));
            // Mark the applied preset active; on failure the selection (and its
            // chip) is left untouched, matching the package set above.
            if applied {
                window.set_selected_template_id(id);
            }
            window.set_status_message(message.into());
        }
    });

    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_filter_create_packages(move |filter| {
        let rows = {
            let mut state = callback_state.borrow_mut();
            state.create_filter = filter.to_string();
            build_create_package_rows(&state)
        };
        if let Some(window) = weak.upgrade() {
            window.set_create_package_rows(ModelRc::new(VecModel::from(rows)));
        }
    });

    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_create_project(move |name| {
        let outcome = {
            let mut state = callback_state.borrow_mut();
            let store = state.store.clone();
            let packages = state.create_packages.iter().cloned().collect::<Vec<_>>();
            create_project(&store, &mut state.config, name.as_str(), &packages)
        };
        let Some(window) = weak.upgrade() else {
            return;
        };
        match outcome {
            // Only tear down the wizard on success: closing it unconditionally
            // (even on failure) used to discard the name and every selected
            // package the user had just entered.
            Ok(project) => {
                window.set_new_project_name(SharedString::new());
                window.set_create_mode(false);
                window.set_create_error(SharedString::new());
                let message = format!("Created {}", project.name);
                refresh_window(&window, callback_state.clone(), message);
                select_project_by_path(&window, callback_state.clone(), &project.path);
            }
            Err(err) => {
                let message = format!("Create failed: {err}");
                window.set_create_error(message.clone().into());
                window.set_status_message(message.into());
            }
        }
    });

    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_add_external_project(move |path| {
        let outcome = {
            let mut state = callback_state.borrow_mut();
            let store = state.store.clone();
            register_project(&store, &mut state.config, PathBuf::from(path.as_str()))
        };
        let Some(window) = weak.upgrade() else {
            return;
        };
        match outcome {
            // Same discard-on-error pattern as on_create_project above: only
            // clear the typed path once it has actually been registered, so a
            // failed add leaves the text in place for the user to correct.
            Ok(project) => {
                window.set_external_project_path(SharedString::new());
                refresh_window(
                    &window,
                    callback_state.clone(),
                    format!("Added {}", project.name),
                );
            }
            Err(err) => {
                refresh_window(
                    &window,
                    callback_state.clone(),
                    format!("Add external failed: {err}"),
                );
            }
        }
    });

    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_browse_external_project(move || {
        let picked = {
            let state = callback_state.borrow();
            pick_folder_near(&state.config.project_root)
        };
        if let Some(window) = weak.upgrade() {
            match picked {
                Some(path) => {
                    window.set_external_project_path(path.display().to_string().into());
                    window.set_status_message("External project path selected".into());
                }
                None => window.set_status_message("External project browse canceled".into()),
            }
        }
    });

    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_open_selected(move |index| {
        let message = {
            let path = selected_path(&callback_state.borrow(), index);
            match path {
                Some(path) => {
                    let mut state = callback_state.borrow_mut();
                    // The launcher is a resident hub now (L9): opening a project
                    // must not quit the launcher, so check for an already-open
                    // session first rather than spawning a second editor
                    // process against the same project directory.
                    if let Some(pid) = active_session_pid(&mut state.config, &path) {
                        format!("Already open in editor (pid {pid})")
                    } else {
                        let store = state.store.clone();
                        match launch_project(&store, &mut state.config, &path) {
                            Ok(mut child) => {
                                // Reap the child once the editor exits so a
                                // launcher that now stays resident indefinitely
                                // doesn't accumulate zombie processes: a zombie
                                // still answers `kill -0` as alive, which would
                                // make active_session_pid/delete_project's
                                // in-use guard permanently wrong for that pid.
                                std::thread::spawn(move || {
                                    let _ = child.wait();
                                });
                                "Opened project in editor".to_string()
                            }
                            Err(err) => format!("Open failed: {err}"),
                        }
                    }
                }
                None => "No project selected".to_string(),
            }
        };
        if let Some(window) = weak.upgrade() {
            refresh_window(&window, callback_state.clone(), message);
        }
    });

    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_reveal_selected(move |index| {
        let message = match selected_path(&callback_state.borrow(), index) {
            Some(path) => match reveal_project(&path) {
                Ok(()) => "Revealed project".to_string(),
                Err(err) => format!("Reveal failed: {err}"),
            },
            None => "No project selected".to_string(),
        };
        if let Some(window) = weak.upgrade() {
            refresh_window(&window, callback_state.clone(), message);
        }
    });

    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_request_delete_selected(move |index| {
        let (name, external, missing) = callback_state
            .borrow()
            .projects
            .get(index as usize)
            .map(|project| (project.name.clone(), project.external, project.missing))
            .unwrap_or_else(|| ("selected project".to_string(), false, false));
        let can_remove = removable_from_list(external, missing);
        let can_trash = movable_to_trash(missing);
        if let Some(window) = weak.upgrade() {
            window.set_confirm_delete(true);
            window.set_pending_delete_name(name.into());
            window.set_pending_delete_can_remove(can_remove);
            window.set_pending_delete_can_trash(can_trash);
            window.set_status_message(delete_prompt(can_remove, can_trash).into());
        }
    });

    let weak = window.as_weak();
    window.on_cancel_delete(move || {
        if let Some(window) = weak.upgrade() {
            window.set_confirm_delete(false);
            window.set_pending_delete_name(SharedString::new());
            window.set_pending_delete_can_remove(false);
            window.set_pending_delete_can_trash(false);
            window.set_status_message("Delete canceled".into());
        }
    });

    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_confirm_delete_selected(move |index| {
        let message = {
            let path = selected_path(&callback_state.borrow(), index);
            match path {
                Some(path) => {
                    let mut state = callback_state.borrow_mut();
                    let store = state.store.clone();
                    match delete_project(&store, &mut state.config, &path, &SystemTrash) {
                        Ok(()) => "Moved project to Trash".to_string(),
                        Err(err) => format!("Delete failed: {err}"),
                    }
                }
                None => "No project selected".to_string(),
            }
        };
        if let Some(window) = weak.upgrade() {
            window.set_selected_index(-1);
            window.set_confirm_delete(false);
            window.set_pending_delete_name(SharedString::new());
            window.set_pending_delete_can_remove(false);
            window.set_pending_delete_can_trash(false);
            refresh_window(&window, callback_state.clone(), message);
        }
    });

    let weak = window.as_weak();
    let callback_state = state;
    window.on_confirm_unregister_selected(move |index| {
        let message = {
            let path = selected_path(&callback_state.borrow(), index);
            match path {
                Some(path) => {
                    let mut state = callback_state.borrow_mut();
                    let store = state.store.clone();
                    match unregister_project(&store, &mut state.config, &path) {
                        Ok(()) => "Removed project from list".to_string(),
                        Err(err) => format!("Remove failed: {err}"),
                    }
                }
                None => "No project selected".to_string(),
            }
        };
        if let Some(window) = weak.upgrade() {
            window.set_selected_index(-1);
            window.set_confirm_delete(false);
            window.set_pending_delete_name(SharedString::new());
            window.set_pending_delete_can_remove(false);
            window.set_pending_delete_can_trash(false);
            refresh_window(&window, callback_state.clone(), message);
        }
    });
}

/// Whether the delete banner should offer "Remove from List" for a project
/// with these flags. Removing from the list drops the launcher's known/recent
/// entry without touching disk, so it is offered when the folder is `missing`
/// (gone from disk -- it can never be moved to Trash, and would otherwise be
/// stuck in the list forever) or when the project is `external` (registered
/// from outside the launcher's project root, where removing the entry and
/// deleting the folder are two distinct user intents).
fn removable_from_list(external: bool, missing: bool) -> bool {
    external || missing
}

/// Whether the delete banner should offer "Move to Trash": only while the
/// folder still exists on disk, since there is nothing to trash for a missing
/// folder.
fn movable_to_trash(missing: bool) -> bool {
    !missing
}

/// The status-line confirmation prompt for the delete banner, matching which
/// actions the banner actually offers for the selected project.
fn delete_prompt(can_remove: bool, can_trash: bool) -> &'static str {
    match (can_remove, can_trash) {
        (true, true) => "Confirm removing project from the list or moving it to Trash",
        (true, false) => "Confirm removing project from the list",
        (false, true) => "Confirm moving project to Trash",
        // A project is always either present (Trash) or missing (Remove from
        // List), so the banner is never shown with neither action available.
        (false, false) => "Confirm removing project",
    }
}

fn refresh_window(
    window: &AppWindow,
    state: Rc<RefCell<LauncherUiState>>,
    message: impl Into<String>,
) {
    let (rows, project_root, empty_message, selected_index) = {
        let mut state = state.borrow_mut();
        state.projects =
            scan_projects_with_editor_manifest(&state.config, state.editor_manifest.as_ref());
        let rows = state
            .projects
            .iter()
            .map(project_row)
            .collect::<Vec<ProjectRow>>();
        (
            rows,
            state.config.project_root.display().to_string(),
            empty_projects_message(&state.config.project_root),
            window.get_selected_index(),
        )
    };

    window.set_projects(ModelRc::new(VecModel::from(rows)));
    window.set_project_root(project_root.clone().into());
    window.set_project_root_input(project_root.into());
    window.set_empty_projects_message(empty_message.into());
    window.set_status_message(message.into().into());

    if selected_index >= 0 {
        select_project(window, state, selected_index);
    } else {
        clear_selection(window);
    }
}

fn pick_folder_near(start: &Path) -> Option<PathBuf> {
    let dialog = rfd::FileDialog::new();
    let dialog = if start.is_dir() {
        dialog.set_directory(start)
    } else {
        dialog
    };
    dialog.pick_folder()
}

fn empty_projects_message(project_root: &Path) -> String {
    if project_root.exists() {
        format!(
            "No projects found in {}. Click New Project to create one.",
            project_root.display()
        )
    } else {
        format!(
            "Project root does not exist: {}. Click New Project to create it.",
            project_root.display()
        )
    }
}

fn select_project(window: &AppWindow, state: Rc<RefCell<LauncherUiState>>, index: i32) {
    let state = state.borrow();
    let Some(project) = state.projects.get(index as usize).cloned() else {
        clear_selection(window);
        return;
    };
    window.set_confirm_delete(false);
    window.set_pending_delete_name(SharedString::new());
    window.set_has_selection(true);
    window.set_selected_name(project.name.clone().into());
    window.set_selected_path(project.path.display().to_string().into());
    window.set_selected_status(project.status.clone().into());
    window.set_selected_details(project_details(&project).into());
    window.set_selected_valid(project.valid);
}

fn clear_selection(window: &AppWindow) {
    window.set_confirm_delete(false);
    window.set_pending_delete_name(SharedString::new());
    window.set_has_selection(false);
    window.set_selected_name(SharedString::new());
    window.set_selected_path(SharedString::new());
    window.set_selected_status(SharedString::new());
    window.set_selected_details(SharedString::new());
    window.set_selected_valid(false);
}

fn select_project_by_path(window: &AppWindow, state: Rc<RefCell<LauncherUiState>>, path: &PathBuf) {
    let index = state
        .borrow()
        .projects
        .iter()
        .position(|project| project.path == *path)
        .map(|index| index as i32)
        .unwrap_or(-1);
    window.set_selected_index(index);
    if index >= 0 {
        select_project(window, state, index);
    } else {
        clear_selection(window);
    }
}

fn selected_path(state: &LauncherUiState, index: i32) -> Option<PathBuf> {
    state
        .projects
        .get(index as usize)
        .map(|project| project.path.clone())
}

fn project_row(project: &ProjectInfo) -> ProjectRow {
    ProjectRow {
        name: project.name.clone().into(),
        path: project.path.display().to_string().into(),
        status: project.status.clone().into(),
        details: project_details(project).into(),
        valid: project.valid,
        external: project.external,
    }
}

fn refresh_create_package_options(state: &mut LauncherUiState) {
    let selected = state.create_packages.iter().cloned().collect::<Vec<_>>();
    state.create_package_options = package_options_for_selection_with_editor_manifest(
        &selected,
        state.editor_manifest.as_ref(),
    )
    .unwrap_or_default();
}

/// Display order for the wizard's package list. Platform sits right after
/// Core: it is the one selection that unlocks File > Build in the editor, but
/// the raw catalog order buries it after ~19 feature rows.
const PACKAGE_GROUP_ORDER: [&str; 5] = ["Core", "Platform", "Build", "Feature", "Tooling"];

fn package_group_header(domain: &str) -> String {
    match domain {
        "Platform" => "Platform target (required for File > Build)".to_string(),
        other => other.to_string(),
    }
}

/// Build the wizard's package rows grouped by domain (Core, Platform, Build,
/// Feature, Tooling) with a non-interactive header row per non-empty group, optionally
/// narrowed by a case-insensitive substring filter over id/name/description.
/// Each package row carries its stable `option_index` into
/// `state.create_package_options` so toggling a filtered/grouped row still
/// targets the right underlying package regardless of display position.
fn build_create_package_rows(state: &LauncherUiState) -> Vec<PackageRow> {
    let filter = state.create_filter.trim().to_lowercase();
    let matches = |package: &ProjectPackageInfo| {
        filter.is_empty()
            || package.id.to_lowercase().contains(&filter)
            || package.display_name.to_lowercase().contains(&filter)
            || package.description.to_lowercase().contains(&filter)
    };

    let mut rows = Vec::new();
    for group in PACKAGE_GROUP_ORDER {
        let members = state
            .create_package_options
            .iter()
            .enumerate()
            .filter(|(_, package)| package.domain == group && matches(package));
        let mut members = members.peekable();
        if members.peek().is_none() {
            continue;
        }
        rows.push(PackageRow {
            id: SharedString::new(),
            name: package_group_header(group).into(),
            description: SharedString::new(),
            domain: SharedString::new(),
            state: SharedString::new(),
            action: SharedString::new(),
            requested: false,
            enabled: false,
            editable: false,
            is_header: true,
            option_index: -1,
        });
        for (option_index, package) in members {
            let mut row = package_row(package);
            row.option_index = option_index as i32;
            rows.push(row);
        }
    }
    rows
}

fn package_row(package: &ProjectPackageInfo) -> PackageRow {
    PackageRow {
        id: package.id.clone().into(),
        name: package.display_name.clone().into(),
        description: package.description.clone().into(),
        domain: package.domain.clone().into(),
        state: package_state(package).into(),
        action: package_action(package).into(),
        requested: package.requested,
        enabled: package.enabled,
        editable: package.editable,
        is_header: false,
        option_index: 0,
    }
}

fn package_state(package: &ProjectPackageInfo) -> &'static str {
    if !package.supported {
        "Unsupported"
    } else if !package.editable {
        "Required"
    } else if package.requested {
        "Selected"
    } else if package.enabled {
        "Dependency"
    } else if package.editable {
        "Available"
    } else {
        "Required"
    }
}

fn package_action(package: &ProjectPackageInfo) -> &'static str {
    if !package.supported {
        ""
    } else if !package.editable {
        // The only non-editable-but-supported rows are `kind = "required"`
        // packages (e.g. Acacia Core): always on, never a user choice. Give
        // them a static label instead of a blank button so the row doesn't
        // look broken.
        if package.enabled {
            "Included"
        } else {
            "Unavailable"
        }
    } else if package.requested {
        "Remove"
    } else if package.enabled {
        // Pulled in only because another selected package depends on it;
        // there is nothing to "Add" since it is already active.
        ""
    } else {
        "Add"
    }
}

/// Preview the folder + acacia.toml `name` the project will actually get: the
/// display name typed in the wizard is silently slugified for both, and
/// otherwise never shown anywhere before Create is pressed.
fn preview_project_path(state: &LauncherUiState, name: &str) -> String {
    match slug_from_project_name(name) {
        Ok(slug) => format!(
            "Will be created as \"{slug}\" at {}",
            state.config.project_root.join(&slug).display()
        ),
        Err(_) => String::new(),
    }
}

fn project_details(project: &ProjectInfo) -> String {
    let packages = if project.engine_packages.is_empty() {
        "No engine slices".to_string()
    } else {
        project.engine_packages.join(", ")
    };
    let targets = if project.platform_targets.is_empty() {
        "No platform target package enabled".to_string()
    } else {
        project.platform_targets.join(", ")
    };
    format!("{packages}\nTargets: {targets}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_state(project_root: PathBuf) -> LauncherUiState {
        let user_root = project_root
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("launcher-user-data");
        LauncherUiState {
            store: LauncherStore::at(user_root),
            config: LauncherConfig {
                project_root,
                ..LauncherConfig::default()
            },
            editor_manifest: None,
            projects: Vec::new(),
            create_packages: BTreeSet::new(),
            create_package_options: Vec::new(),
            create_filter: String::new(),
        }
    }

    #[test]
    fn preview_project_path_shows_the_slug_create_project_will_actually_use() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("projects");
        let state = test_state(root.clone());

        let preview = preview_project_path(&state, "Dogfood Quest");

        assert!(preview.contains("dogfood-quest"));
        assert!(preview.contains(&root.join("dogfood-quest").display().to_string()));
    }

    #[test]
    fn preview_project_path_is_blank_for_a_name_with_no_letters_or_digits() {
        let temp = tempfile::tempdir().unwrap();
        let state = test_state(temp.path().join("projects"));

        assert_eq!(preview_project_path(&state, "!!!"), "");
    }

    #[test]
    fn delete_rule_offers_remove_from_list_for_a_missing_internal_project() {
        // The bug this fixes: a project whose folder was deleted while sitting
        // inside the project root used to get NEITHER action -- Delete needs
        // the folder, and Remove-from-List was external-only -- so it was
        // permanently stuck in the list.
        assert!(removable_from_list(false, true));
        assert!(!movable_to_trash(true));
    }

    #[test]
    fn delete_rule_offers_remove_from_list_for_a_missing_external_project() {
        assert!(removable_from_list(true, true));
        assert!(!movable_to_trash(true));
    }

    #[test]
    fn delete_rule_offers_only_trash_for_an_existing_internal_project() {
        assert!(!removable_from_list(false, false));
        assert!(movable_to_trash(false));
    }

    #[test]
    fn delete_rule_offers_both_for_an_existing_external_project() {
        assert!(removable_from_list(true, false));
        assert!(movable_to_trash(false));
    }

    #[test]
    fn delete_prompt_matches_the_offered_actions() {
        assert_eq!(
            delete_prompt(true, true),
            "Confirm removing project from the list or moving it to Trash"
        );
        assert_eq!(
            delete_prompt(true, false),
            "Confirm removing project from the list"
        );
        assert_eq!(
            delete_prompt(false, true),
            "Confirm moving project to Trash"
        );
    }

    /// The delete banner's two action buttons must be gated on the derived
    /// remove/trash booleans (so a missing-folder project inside the project
    /// root can still be removed from the list), not on the old external-only
    /// property that left such rows with no available action.
    #[test]
    fn delete_banner_gates_actions_on_remove_and_trash_booleans() {
        let ui_src = include_str!("../ui/main.slint");
        assert!(
            !ui_src.contains("pending-delete-external"),
            "main.slint: the external-only delete gating must be replaced by the \
             remove/trash booleans"
        );
        assert!(
            ui_src.contains("if root.pending-delete-can-remove"),
            "main.slint: Remove from List must be gated on pending-delete-can-remove"
        );
        assert!(
            ui_src.contains("if root.pending-delete-can-trash"),
            "main.slint: Move to Trash must be gated on pending-delete-can-trash"
        );
    }

    fn test_package(
        supported: bool,
        requested: bool,
        enabled: bool,
        editable: bool,
    ) -> ProjectPackageInfo {
        ProjectPackageInfo {
            id: "acacia-test".to_string(),
            display_name: "Test".to_string(),
            description: "Test package".to_string(),
            domain: "Feature".to_string(),
            supported,
            requested,
            enabled,
            editable,
        }
    }

    #[test]
    fn package_action_hides_the_button_for_an_unrequested_dependency() {
        // Pulled in only because another selected package needs it: already
        // active, so "Add" would be a confusing no-op affordance.
        let dependency = test_package(true, false, true, true);
        assert_eq!(package_action(&dependency), "");
    }

    #[test]
    fn package_action_offers_add_for_a_truly_unselected_package() {
        let available = test_package(true, false, false, true);
        assert_eq!(package_action(&available), "Add");
    }

    #[test]
    fn package_action_offers_remove_for_a_selected_package() {
        let selected = test_package(true, true, true, true);
        assert_eq!(package_action(&selected), "Remove");
    }

    #[test]
    fn package_action_labels_a_non_editable_enabled_package_as_included() {
        // e.g. Acacia Core: kind = required, always enabled, never editable.
        let required = test_package(true, false, true, false);
        assert_eq!(package_action(&required), "Included");
    }

    #[test]
    fn package_action_is_blank_for_an_unsupported_package() {
        let unsupported = test_package(false, false, false, false);
        assert_eq!(package_action(&unsupported), "");
    }

    fn test_package_named(id: &str, domain: &str) -> ProjectPackageInfo {
        ProjectPackageInfo {
            id: id.to_string(),
            display_name: format!("{id} display"),
            description: format!("{id} description"),
            domain: domain.to_string(),
            supported: true,
            requested: false,
            enabled: false,
            editable: true,
        }
    }

    #[test]
    fn build_create_package_rows_groups_platform_before_feature() {
        let temp = tempfile::tempdir().unwrap();
        let mut state = test_state(temp.path().join("projects"));
        state.create_package_options = vec![
            test_package_named("acacia-render2d", "Feature"),
            test_package_named("acacia-platform-linux", "Platform"),
            test_package_named("acacia-core", "Core"),
        ];

        let rows = build_create_package_rows(&state);

        let headers = rows
            .iter()
            .filter(|row| row.is_header)
            .map(|row| row.name.as_str().to_string())
            .collect::<Vec<_>>();
        assert_eq!(
            headers,
            vec![
                "Core".to_string(),
                "Platform target (required for File > Build)".to_string(),
                "Feature".to_string(),
            ]
        );
        let platform_header = rows
            .iter()
            .position(|row| row.is_header && row.name.as_str().contains("Platform"))
            .unwrap();
        let platform_package = rows
            .iter()
            .position(|row| row.id.as_str() == "acacia-platform-linux")
            .unwrap();
        let feature_header = rows
            .iter()
            .position(|row| row.is_header && row.name.as_str() == "Feature")
            .unwrap();
        assert!(platform_header < platform_package);
        assert!(platform_package < feature_header);
    }

    #[test]
    fn build_create_package_rows_option_index_targets_the_underlying_package() {
        let temp = tempfile::tempdir().unwrap();
        let mut state = test_state(temp.path().join("projects"));
        state.create_package_options = vec![
            test_package_named("acacia-render2d", "Feature"),
            test_package_named("acacia-render3d", "Feature"),
        ];

        let rows = build_create_package_rows(&state);
        let render3d_row = rows
            .iter()
            .find(|row| row.id.as_str() == "acacia-render3d")
            .unwrap();

        // Grouping/filtering reorders the display list, so toggling a row
        // must key off its stable option-index rather than its position here.
        assert_eq!(
            state.create_package_options[render3d_row.option_index as usize].id,
            "acacia-render3d"
        );
    }

    #[test]
    fn build_create_package_rows_filters_case_insensitively_and_drops_empty_groups() {
        let temp = tempfile::tempdir().unwrap();
        let mut state = test_state(temp.path().join("projects"));
        state.create_package_options = vec![
            test_package_named("acacia-render2d", "Feature"),
            test_package_named("acacia-platform-linux", "Platform"),
        ];
        state.create_filter = "RENDER".to_string();

        let rows = build_create_package_rows(&state);

        let packages = rows.iter().filter(|row| !row.is_header).collect::<Vec<_>>();
        assert_eq!(packages.len(), 1);
        assert_eq!(packages[0].id.as_str(), "acacia-render2d");
        assert!(rows
            .iter()
            .all(|row| !(row.is_header && row.name.as_str().contains("Platform"))));
    }

    /// INVARIANT (dogfood finding X3, corrected): the originally shipped fix
    /// (a per-row `scroll-event` handler on `ProjectCard`'s `TouchArea` plus a
    /// `WheelScrollArea` wrapper inside `PackageCard`) could never fire.
    /// Slint 1.16's `ListView` is built on `Flickable`, and
    /// `Flickable::handle_mouse_filter`'s `MouseEvent::Wheel` arm intercepts a
    /// `TouchPhase::Started` event unconditionally (confirmed in the vendored
    /// `i-slint-core` `items/flickable.rs`) -- Flickable, an ancestor of every
    /// row, swallows the event before any row's `TouchArea` ever sees it,
    /// discrete notch or not. The real fix (`wheel_scroll`) is a
    /// window-level winit hook that normalizes a `Started` notch into a
    /// synthetic `PointerScrolled` dispatch, which needs none of the per-row
    /// plumbing.
    #[test]
    fn launcher_lists_have_no_inert_per_row_wheel_scaffolding() {
        let ui_src = include_str!("../ui/main.slint");

        assert!(
            !ui_src.contains("WheelScrollArea"),
            "main.slint: the inert X3 WheelScrollArea workaround must be fully removed"
        );
        assert!(
            !ui_src.contains("list-viewport-y") && !ui_src.contains("target-viewport-y"),
            "main.slint: the inert X3 forwarded-viewport plumbing must be fully removed"
        );
        assert!(
            !ui_src.contains("scroll-event(event) => {"),
            "main.slint: the inert X3 row scroll-event handler must be fully removed"
        );
    }

    /// INVARIANT (dogfood finding X3, corrected): the window-level winit hook
    /// (`wheel_scroll::install_wheel_scroll_hook`) must be installed on the
    /// launcher's single window.
    #[test]
    fn wheel_scroll_hook_is_installed_on_the_launcher_window() {
        let main_src = include_str!("main.rs");
        assert!(
            main_src.contains("install_wheel_scroll_hook(window.window());"),
            "the launcher window must install the wheel-scroll hook at startup"
        );
    }
}
