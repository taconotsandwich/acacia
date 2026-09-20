use super::*;
use acacia_launcher_app::presentation::{
    empty_projects_message, movable_to_trash, project_details, removable_from_list,
    PackageChoiceRow,
};
use acacia_launcher_app::ProjectInfo;

pub(super) fn refresh_window(
    window: &AppWindow,
    state: Rc<RefCell<LauncherController>>,
    message: impl Into<String>,
) {
    state.borrow_mut().refresh();
    present_projects(window, &state.borrow());
    window.set_status_message(message.into().into());
}

pub(super) fn present_projects(window: &AppWindow, state: &LauncherController) {
    window.set_projects(ModelRc::new(VecModel::from(
        state.projects().iter().map(project_row).collect::<Vec<_>>(),
    )));
    window.set_project_root(state.project_root().display().to_string().into());
    window.set_project_root_input(state.project_root().display().to_string().into());
    window.set_empty_projects_message(empty_projects_message(state.project_root()).into());
    window.set_selected_index(state.selected_index());
    let selection = state.selection();
    window.set_has_selection(selection.is_some());
    window.set_selected_name(selection.map(|p| p.name.clone()).unwrap_or_default().into());
    window.set_selected_path(
        selection
            .map(|p| p.path.display().to_string())
            .unwrap_or_default()
            .into(),
    );
    window.set_selected_status(
        selection
            .map(|p| p.status.clone())
            .unwrap_or_default()
            .into(),
    );
    window.set_selected_details(selection.map(project_details).unwrap_or_default().into());
    window.set_selected_valid(selection.is_some_and(|p| p.valid));
    let pending = state.pending_removal();
    window.set_confirm_delete(pending.is_some());
    window.set_pending_delete_name(pending.map(|p| p.name.clone()).unwrap_or_default().into());
    window.set_pending_delete_can_remove(
        pending.is_some_and(|p| removable_from_list(p.external, p.missing)),
    );
    window.set_pending_delete_can_trash(pending.is_some_and(|p| movable_to_trash(p.missing)));
}

pub(super) fn present_wizard(window: &AppWindow, state: &LauncherController) {
    let wizard = state.wizard();
    window.set_create_mode(wizard.open);
    window.set_selected_template_id(wizard.template_id.clone().into());
    window.set_package_filter(wizard.filter.clone().into());
    window.set_create_package_rows(ModelRc::new(VecModel::from(
        wizard
            .rows()
            .into_iter()
            .map(package_row)
            .collect::<Vec<_>>(),
    )));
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

fn package_row(row: PackageChoiceRow) -> PackageRow {
    PackageRow {
        id: row.id.into(),
        name: row.name.into(),
        description: row.description.into(),
        domain: row.domain.into(),
        state: row.state.into(),
        action: row.action.into(),
        requested: row.requested,
        enabled: row.enabled,
        editable: row.editable,
        is_header: row.is_header,
    }
}
