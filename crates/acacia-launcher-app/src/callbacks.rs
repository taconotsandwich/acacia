use super::view::*;
use super::*;
use acacia_launcher_app::presentation::{
    delete_prompt, movable_to_trash, removable_from_list, ProjectOpen, ProjectRemoval,
};
use acacia_launcher_app::{EditorStartup, SystemTrash};

pub(super) fn bind_callbacks(window: &AppWindow, state: Rc<RefCell<LauncherController>>) {
    let weak = window.as_weak();
    let shared = state.clone();
    window.on_refresh(move || {
        if let Some(window) = weak.upgrade() {
            refresh_window(&window, shared.clone(), "Projects refreshed");
        }
    });
    let weak = window.as_weak();
    let shared = state.clone();
    window.on_select_project(move |index| {
        shared.borrow_mut().select(index);
        if let Some(window) = weak.upgrade() {
            present_projects(&window, &shared.borrow());
        }
    });
    let weak = window.as_weak();
    let shared = state.clone();
    window.on_apply_project_root(move |path| {
        let message = match shared
            .borrow_mut()
            .change_project_root(PathBuf::from(path.as_str()))
        {
            Ok(()) => "Project root updated".to_string(),
            Err(error) => format!("Project root failed: {error}"),
        };
        if let Some(window) = weak.upgrade() {
            refresh_window(&window, shared.clone(), message);
        }
    });
    let weak = window.as_weak();
    let shared = state.clone();
    window.on_browse_project_root(move || {
        let picked = pick_folder_near(shared.borrow().project_root());
        let message = match picked {
            Some(path) => match shared.borrow_mut().change_project_root(path) {
                Ok(()) => "Project root updated".to_string(),
                Err(error) => format!("Project root failed: {error}"),
            },
            None => "Project root browse canceled".into(),
        };
        if let Some(window) = weak.upgrade() {
            refresh_window(&window, shared.clone(), message);
        }
    });
    let weak = window.as_weak();
    let shared = state.clone();
    window.on_preview_project_name(move |name| {
        if let Some(window) = weak.upgrade() {
            window.set_new_project_preview(
                shared.borrow().preview_project_path(name.as_str()).into(),
            );
        }
    });
    let weak = window.as_weak();
    let shared = state.clone();
    window.on_start_create_project(move || {
        let message = match shared.borrow_mut().start_create() {
            Ok(()) => "Choose packages for a new project".to_string(),
            Err(error) => format!("Default template failed to load: {error}"),
        };
        if let Some(window) = weak.upgrade() {
            window.set_new_project_name(SharedString::new());
            window.set_create_error(SharedString::new());
            window.set_new_project_preview(SharedString::new());
            window.set_project_root_input(
                shared.borrow().project_root().display().to_string().into(),
            );
            present_wizard(&window, &shared.borrow());
            window.set_status_message(message.into());
        }
    });
    let weak = window.as_weak();
    let shared = state.clone();
    window.on_cancel_create_project(move || {
        shared.borrow_mut().cancel_create();
        if let Some(window) = weak.upgrade() {
            present_wizard(&window, &shared.borrow());
            window.set_create_error(SharedString::new());
            window.set_status_message("Create canceled".into());
        }
    });
    let weak = window.as_weak();
    let shared = state.clone();
    window.on_toggle_create_package(move |id, enabled| {
        let message = if shared.borrow_mut().toggle_package(id.as_str(), enabled) {
            format!("{} {id}", if enabled { "Selected" } else { "Removed" })
        } else {
            "Package cannot be changed".to_string()
        };
        if let Some(window) = weak.upgrade() {
            present_wizard(&window, &shared.borrow());
            window.set_status_message(message.into());
        }
    });
    let weak = window.as_weak();
    let shared = state.clone();
    window.on_apply_template_preset(move |id| {
        let message = match shared.borrow_mut().apply_template(id.as_str()) {
            Ok(()) => format!("Applied {id} template"),
            Err(error) => format!("Template failed: {error}"),
        };
        if let Some(window) = weak.upgrade() {
            present_wizard(&window, &shared.borrow());
            window.set_status_message(message.into());
        }
    });
    let weak = window.as_weak();
    let shared = state.clone();
    window.on_filter_create_packages(move |filter| {
        shared.borrow_mut().filter_packages(filter.as_str());
        if let Some(window) = weak.upgrade() {
            present_wizard(&window, &shared.borrow());
        }
    });
    let weak = window.as_weak();
    let shared = state.clone();
    window.on_create_project(move |name| {
        let result = shared.borrow_mut().create(name.as_str());
        let Some(window) = weak.upgrade() else {
            return;
        };
        match result {
            Ok(project) => {
                window.set_new_project_name(SharedString::new());
                window.set_create_error(SharedString::new());
                present_projects(&window, &shared.borrow());
                window.set_status_message(format!("Created {}", project.name).into());
            }
            Err(error) => {
                let message = format!("Create failed: {error}");
                window.set_create_error(message.clone().into());
                window.set_status_message(message.into());
            }
        }
        present_wizard(&window, &shared.borrow());
    });
    let weak = window.as_weak();
    let shared = state.clone();
    window.on_add_external_project(move |path| {
        let result = shared.borrow_mut().register(PathBuf::from(path.as_str()));
        if let Some(window) = weak.upgrade() {
            let message = match result {
                Ok(project) => {
                    window.set_external_project_path(SharedString::new());
                    format!("Added {}", project.name)
                }
                Err(error) => format!("Add external failed: {error}"),
            };
            refresh_window(&window, shared.clone(), message);
        }
    });
    let weak = window.as_weak();
    let shared = state.clone();
    window.on_browse_external_project(move || {
        let picked = pick_folder_near(shared.borrow().project_root());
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
    let shared = state.clone();
    window.on_open_selected(move |index| {
        let status_window = weak.clone();
        let message = match shared.borrow_mut().open(index, move |startup| {
            report_editor_startup(status_window, startup)
        }) {
            Ok(ProjectOpen::Opening) => "Opening project in editor...".to_string(),
            Ok(ProjectOpen::AlreadyOpen(pid)) => format!("Already open in editor (pid {pid})"),
            Err(error) => format!("Open failed: {error}"),
        };
        if let Some(window) = weak.upgrade() {
            refresh_window(&window, shared.clone(), message);
        }
    });
    let weak = window.as_weak();
    let shared = state.clone();
    window.on_reveal_selected(move |index| {
        let message = match shared.borrow().reveal(index) {
            Ok(()) => "Revealed project".to_string(),
            Err(error) => format!("Reveal failed: {error}"),
        };
        if let Some(window) = weak.upgrade() {
            refresh_window(&window, shared.clone(), message);
        }
    });
    let weak = window.as_weak();
    let shared = state.clone();
    window.on_request_delete_selected(move |index| {
        shared.borrow_mut().request_removal(index);
        if let Some(window) = weak.upgrade() {
            let state = shared.borrow();
            present_projects(&window, &state);
            if let Some(project) = state.pending_removal() {
                window.set_status_message(
                    delete_prompt(
                        removable_from_list(project.external, project.missing),
                        movable_to_trash(project.missing),
                    )
                    .into(),
                );
            }
        }
    });
    let weak = window.as_weak();
    let shared = state.clone();
    window.on_cancel_delete(move || {
        shared.borrow_mut().cancel_removal();
        if let Some(window) = weak.upgrade() {
            present_projects(&window, &shared.borrow());
            window.set_status_message("Delete canceled".into());
        }
    });
    let weak = window.as_weak();
    let shared = state.clone();
    window.on_confirm_delete_selected(move || {
        let message = match shared
            .borrow_mut()
            .remove_pending(ProjectRemoval::Trash, &SystemTrash)
        {
            Ok(()) => "Moved project to Trash".to_string(),
            Err(error) => format!("Delete failed: {error}"),
        };
        if let Some(window) = weak.upgrade() {
            refresh_window(&window, shared.clone(), message);
        }
    });
    let weak = window.as_weak();
    window.on_confirm_unregister_selected(move || {
        let message = match state
            .borrow_mut()
            .remove_pending(ProjectRemoval::Unregister, &SystemTrash)
        {
            Ok(()) => "Removed project from list".to_string(),
            Err(error) => format!("Remove failed: {error}"),
        };
        if let Some(window) = weak.upgrade() {
            refresh_window(&window, state.clone(), message);
        }
    });
}

fn report_editor_startup(window: slint::Weak<AppWindow>, startup: EditorStartup) {
    let message = match startup {
        EditorStartup::Ready => "Opened project in editor".to_string(),
        EditorStartup::Failed(reason) => format!("Open failed: {reason}"),
        EditorStartup::TimedOut => {
            "Editor has not confirmed the project opened; check the editor log".to_string()
        }
    };
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(window) = window.upgrade() {
            window.set_status_message(message.into());
        }
    });
}
