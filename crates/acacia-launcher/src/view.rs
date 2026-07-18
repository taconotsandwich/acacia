use super::*;

/// Whether the delete banner should offer "Remove from List" for a project
/// with these flags. Removing from the list drops the launcher's known/recent
/// entry without touching disk, so it is offered when the folder is `missing`
/// (gone from disk -- it can never be moved to Trash, and would otherwise be
/// stuck in the list forever) or when the project is `external` (registered
/// from outside the launcher's project root, where removing the entry and
/// deleting the folder are two distinct user intents).
pub(super) fn removable_from_list(external: bool, missing: bool) -> bool {
    external || missing
}

/// Whether the delete banner should offer "Move to Trash": only while the
/// folder still exists on disk, since there is nothing to trash for a missing
/// folder.
pub(super) fn movable_to_trash(missing: bool) -> bool {
    !missing
}

/// The status-line confirmation prompt for the delete banner, matching which
/// actions the banner actually offers for the selected project.
pub(super) fn delete_prompt(can_remove: bool, can_trash: bool) -> &'static str {
    match (can_remove, can_trash) {
        (true, true) => "Confirm removing project from the list or moving it to Trash",
        (true, false) => "Confirm removing project from the list",
        (false, true) => "Confirm moving project to Trash",
        // A project is always either present (Trash) or missing (Remove from
        // List), so the banner is never shown with neither action available.
        (false, false) => "Confirm removing project",
    }
}

pub(super) fn refresh_window(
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

pub(super) fn pick_folder_near(start: &Path) -> Option<PathBuf> {
    let dialog = rfd::FileDialog::new();
    let dialog = if start.is_dir() {
        dialog.set_directory(start)
    } else {
        dialog
    };
    dialog.pick_folder()
}

pub(super) fn empty_projects_message(project_root: &Path) -> String {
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

pub(super) fn select_project(window: &AppWindow, state: Rc<RefCell<LauncherUiState>>, index: i32) {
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

pub(super) fn clear_selection(window: &AppWindow) {
    window.set_confirm_delete(false);
    window.set_pending_delete_name(SharedString::new());
    window.set_has_selection(false);
    window.set_selected_name(SharedString::new());
    window.set_selected_path(SharedString::new());
    window.set_selected_status(SharedString::new());
    window.set_selected_details(SharedString::new());
    window.set_selected_valid(false);
}

pub(super) fn select_project_by_path(
    window: &AppWindow,
    state: Rc<RefCell<LauncherUiState>>,
    path: &PathBuf,
) {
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

pub(super) fn selected_path(state: &LauncherUiState, index: i32) -> Option<PathBuf> {
    state
        .projects
        .get(index as usize)
        .map(|project| project.path.clone())
}

pub(super) fn project_row(project: &ProjectInfo) -> ProjectRow {
    ProjectRow {
        name: project.name.clone().into(),
        path: project.path.display().to_string().into(),
        status: project.status.clone().into(),
        details: project_details(project).into(),
        valid: project.valid,
        external: project.external,
    }
}

pub(super) fn refresh_create_package_options(state: &mut LauncherUiState) {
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

pub(super) fn package_group_header(domain: &str) -> String {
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
pub(super) fn build_create_package_rows(state: &LauncherUiState) -> Vec<PackageRow> {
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

pub(super) fn package_row(package: &ProjectPackageInfo) -> PackageRow {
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

pub(super) fn package_state(package: &ProjectPackageInfo) -> &'static str {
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

pub(super) fn package_action(package: &ProjectPackageInfo) -> &'static str {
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
pub(super) fn preview_project_path(state: &LauncherUiState, name: &str) -> String {
    match slug_from_project_name(name) {
        Ok(slug) => format!(
            "Will be created as \"{slug}\" at {}",
            state.config.project_root.join(&slug).display()
        ),
        Err(_) => String::new(),
    }
}

pub(super) fn project_details(project: &ProjectInfo) -> String {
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
