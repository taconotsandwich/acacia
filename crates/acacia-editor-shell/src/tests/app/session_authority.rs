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
    let application = include_str!("../../app/application.rs");

    assert!(viewport_contract.contains("in property <int> active-tool: 0;"));
    assert!(!viewport_contract.contains("in-out property <int> active-tool"));
    for duplicate in [
        "Rc::new(RefCell::new(PlaySessionState::Stopped))",
        "Rc<RefCell<PlayChild>>",
        "playing: Rc<RefCell<bool>>",
        "paused: Rc<RefCell<bool>>",
    ] {
        assert!(
            !application.contains(duplicate),
            "application root retained duplicate authority `{duplicate}`"
        );
    }
}
