use super::view::*;
use super::*;

pub(super) fn bind_callbacks(window: &AppWindow, state: Rc<RefCell<LauncherUiState>>) {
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
            window.set_selected_template_id(SharedString::new());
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
        let selected_template = weak
            .upgrade()
            .map(|window| window.get_selected_template_id().to_string())
            .unwrap_or_default();
        let outcome = {
            let mut state = callback_state.borrow_mut();
            let store = state.store.clone();
            if selected_template.is_empty() {
                let packages = state.create_packages.iter().cloned().collect::<Vec<_>>();
                create_project(&store, &mut state.config, name.as_str(), &packages)
            } else {
                create_project_from_template(
                    &store,
                    &mut state.config,
                    name.as_str(),
                    &selected_template,
                )
            }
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
                            Ok(mut launch) => {
                                // A spawned process is not an opened project, so
                                // the real verdict is reported later, off this
                                // thread: waiting for a cold editor start here
                                // would freeze the launcher window.
                                //
                                // The same thread then reaps the child once the
                                // editor exits, so a launcher that now stays
                                // resident indefinitely doesn't accumulate
                                // zombie processes: a zombie still answers
                                // `kill -0` as alive, which would make
                                // active_session_pid/delete_project's in-use
                                // guard permanently wrong for that pid.
                                let status_window = weak.clone();
                                std::thread::spawn(move || {
                                    let startup = launch.wait_for_startup();
                                    report_editor_startup(status_window, startup);
                                    let _ = launch.child.wait();
                                });
                                "Opening project in editor...".to_string()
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

/// Put the editor's own startup verdict on the launcher's status line. Called
/// from the watcher thread, so the write is bounced back onto the UI thread.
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
