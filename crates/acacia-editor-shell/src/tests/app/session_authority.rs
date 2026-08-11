#[test]
fn shell_uses_the_session_as_its_only_application_authority() {
    let application = include_str!("../../app/application.rs");
    let registry = include_str!("../../app/action_registry.rs");
    let projects = include_str!("../../app/project_actions/projects.rs");
    let project_windows = include_str!("../../../../acacia-editor-host/src/project_window.rs");
    let live = include_str!("../../app/live_control.rs");

    for (name, source) in [
        ("application.rs", application),
        ("action_registry.rs", registry),
        ("project_actions/projects.rs", projects),
    ] {
        assert!(
            !source.contains("LauncherService"),
            "{name} must use the session-owned launcher capability"
        );
    }
    assert!(!application.contains("pub(super) launcher:"));
    assert!(application.contains("session.register_existing_project(&startup_project_root)"));
    assert!(projects.contains(".project_windows()"));
    assert!(projects.contains(".open(&context.session().borrow(),"));
    assert!(project_windows.contains(".open_project_for_new_window("));
    assert!(project_windows.contains(".create_project_for_new_window("));
    assert!(projects.contains("context.session().borrow().validate_recent_project"));
    assert!(live.contains("dispatch_visible_host_route("));
    assert!(live.contains(".dispatch_spec("));
    assert!(live.contains("dispatcher.actions.session().borrow_mut()"));
    assert!(!application.contains("Rc<RefCell<EditorHost>>"));
    assert!(application.contains("let (host, session) = build_startup_editor("));
    assert!(application.contains("LiveDispatcher::new(host, actions.clone())"));
    assert!(live.contains("host: EditorHost,"));
    assert!(live.contains("actions: ActionContext,"));
    assert!(!live.contains("Rc<RefCell<EditorHost>>"));
    assert!(!live.contains("host.borrow_mut()"));
}

#[test]
fn shell_production_never_wraps_the_stateless_host_in_interior_mutability() {
    fn rust_sources(root: &std::path::Path, sources: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(root).expect("read shell source directory") {
            let path = entry.expect("read shell source entry").path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name == "tests") {
                    continue;
                }
                rust_sources(&path, sources);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                sources.push(path);
            }
        }
    }

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut sources = Vec::new();
    rust_sources(&root, &mut sources);
    for path in sources {
        let source = std::fs::read_to_string(&path).expect("read shell Rust source");
        let production = source.split("\n#[cfg(test)]").next().unwrap_or(&source);
        assert!(
            !production.contains("Rc<RefCell<EditorHost>>"),
            "{} wrapped the stateless host in interior mutability",
            path.display()
        );
    }
}

#[test]
fn active_tool_is_a_one_way_projection_from_session_to_ui_and_renderer() {
    let viewport_contract = include_str!("../../../ui/panels/viewport_contract.slint");
    let refresh = include_str!("../../app/refresh.rs");
    let application = include_str!("../../app/application.rs");

    assert!(viewport_contract.contains("in property <int> active-tool: 0;"));
    assert!(!viewport_contract.contains("in-out property <int> active-tool"));
    assert!(refresh.contains("render.set_viewport_tool(&snapshot.active_tool)"));
    for duplicate in [
        "Rc::new(RefCell::new(PlaySessionState::Stopped))",
        "Rc<RefCell<RuntimePlayBackend>>",
        "playing: Rc<RefCell<bool>>",
        "paused: Rc<RefCell<bool>>",
    ] {
        assert!(
            !application.contains(duplicate),
            "application root retained duplicate authority `{duplicate}`"
        );
    }
}
