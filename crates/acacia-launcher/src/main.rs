use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_launcher::{
    create_project, delete_project, launch_project, register_project, reveal_project,
    scan_projects, set_editor_path, set_project_root, LauncherConfig, LauncherStore, ProjectInfo,
    ProjectTemplate, SystemTrash,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

slint::include_modules!();

struct LauncherUiState {
    store: LauncherStore,
    config: LauncherConfig,
    projects: Vec<ProjectInfo>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let store = LauncherStore::default()?;
    let config = store.load_config()?;
    let state = Rc::new(RefCell::new(LauncherUiState {
        store,
        config,
        projects: Vec::new(),
    }));

    let window = AppWindow::new()?;
    bind_callbacks(&window, state.clone());
    refresh_window(&window, state.clone(), "Ready");
    window.run()?;
    Ok(())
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
    window.on_apply_editor_path(move |path| {
        let message = {
            let mut state = callback_state.borrow_mut();
            let store = state.store.clone();
            let path = path.as_str().trim();
            let path = if path.is_empty() {
                None
            } else {
                Some(PathBuf::from(path))
            };
            match set_editor_path(&store, &mut state.config, path) {
                Ok(()) => "Editor path updated".to_string(),
                Err(err) => format!("Editor path failed: {err}"),
            }
        };
        if let Some(window) = weak.upgrade() {
            refresh_window(&window, callback_state.clone(), message);
        }
    });

    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_create_project(move |name, game_2d| {
        let message = {
            let mut state = callback_state.borrow_mut();
            let store = state.store.clone();
            let template = if game_2d {
                ProjectTemplate::Game2D
            } else {
                ProjectTemplate::Default3D
            };
            match create_project(&store, &mut state.config, name.as_str(), template) {
                Ok(project) => format!("Created {}", project.name),
                Err(err) => format!("Create failed: {err}"),
            }
        };
        if let Some(window) = weak.upgrade() {
            window.set_new_project_name(SharedString::new());
            refresh_window(&window, callback_state.clone(), message);
        }
    });

    let weak = window.as_weak();
    let callback_state = state.clone();
    window.on_add_external_project(move |path| {
        let message = {
            let mut state = callback_state.borrow_mut();
            let store = state.store.clone();
            match register_project(&store, &mut state.config, PathBuf::from(path.as_str())) {
                Ok(project) => format!("Added {}", project.name),
                Err(err) => format!("Add external failed: {err}"),
            }
        };
        if let Some(window) = weak.upgrade() {
            window.set_external_project_path(SharedString::new());
            refresh_window(&window, callback_state.clone(), message);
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
                    let store = state.store.clone();
                    match launch_project(&store, &mut state.config, &path) {
                        Ok(_child) => {
                            if let Some(window) = weak.upgrade() {
                                window.hide().ok();
                            }
                            slint::quit_event_loop().ok();
                            return;
                        }
                        Err(err) => format!("Open failed: {err}"),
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
        let name = callback_state
            .borrow()
            .projects
            .get(index as usize)
            .map(|project| project.name.clone())
            .unwrap_or_else(|| "selected project".to_string());
        if let Some(window) = weak.upgrade() {
            window.set_confirm_delete(true);
            window.set_pending_delete_name(name.into());
            window.set_status_message("Confirm moving project to Trash".into());
        }
    });

    let weak = window.as_weak();
    window.on_cancel_delete(move || {
        if let Some(window) = weak.upgrade() {
            window.set_confirm_delete(false);
            window.set_pending_delete_name(SharedString::new());
            window.set_status_message("Delete canceled".into());
        }
    });

    let weak = window.as_weak();
    let callback_state = state;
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
            refresh_window(&window, callback_state.clone(), message);
        }
    });
}

fn refresh_window(
    window: &AppWindow,
    state: Rc<RefCell<LauncherUiState>>,
    message: impl Into<String>,
) {
    let (rows, project_root, editor_path, selected_index) = {
        let mut state = state.borrow_mut();
        state.projects = scan_projects(&state.config);
        let rows = state
            .projects
            .iter()
            .map(project_row)
            .collect::<Vec<ProjectRow>>();
        let editor_path = state
            .config
            .editor_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        (
            rows,
            state.config.project_root.display().to_string(),
            editor_path,
            window.get_selected_index(),
        )
    };

    window.set_projects(ModelRc::new(VecModel::from(rows)));
    window.set_project_root(project_root.into());
    window.set_editor_path(editor_path.into());
    window.set_status_message(message.into().into());

    if selected_index >= 0 {
        select_project(window, state, selected_index);
    } else {
        clear_selection(window);
    }
}

fn select_project(window: &AppWindow, state: Rc<RefCell<LauncherUiState>>, index: i32) {
    let state = state.borrow();
    let Some(project) = state.projects.get(index as usize) else {
        clear_selection(window);
        return;
    };
    window.set_confirm_delete(false);
    window.set_pending_delete_name(SharedString::new());
    window.set_has_selection(true);
    window.set_selected_name(project.name.clone().into());
    window.set_selected_path(project.path.display().to_string().into());
    window.set_selected_status(project.status.clone().into());
    window.set_selected_details(project_details(project).into());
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
