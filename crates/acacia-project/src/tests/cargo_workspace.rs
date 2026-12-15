use super::*;

#[test]
fn defaults_match_engine_profiles_for_managed_and_native_projects() {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let expected = profiles(engine).unwrap();
    for members in [vec![], vec!["scripts"]] {
        let project = tempfile::tempdir().unwrap();
        write_default(project.path(), &members).unwrap();
        let manifest = load(project.path()).unwrap();
        assert_eq!(manifest["profile"].as_table().unwrap(), &expected);
        assert_eq!(
            manifest["workspace"]["members"].as_array().unwrap().len(),
            members.len()
        );
    }
}

#[test]
fn requires_a_workspace_at_the_project_root() {
    let project = tempfile::tempdir().unwrap();
    assert!(matches!(
        load(project.path()),
        Err(ProjectWorkspaceError::Read { .. })
    ));
    std::fs::write(project.path().join("Cargo.toml"), "[package]\nname = 'probe'\n").unwrap();
    assert!(matches!(
        load(project.path()),
        Err(ProjectWorkspaceError::MissingWorkspaceTable { .. })
    ));
}

#[test]
fn custom_profile_inherits_project_values_and_rejects_cycles() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("Cargo.toml"), "[workspace]\n[profile.release]\npanic = 'abort'\n[profile.web-release]\ninherits = 'release'\n[profile.a]\ninherits = 'b'\n[profile.b]\ninherits = 'a'\n").unwrap();
    assert_eq!(
        profile_value(project.path(), "web-release", "panic")
            .unwrap()
            .unwrap()
            .as_str(),
        Some("abort")
    );
    assert!(matches!(
        profile_value(project.path(), "a", "panic"),
        Err(ProjectWorkspaceError::CyclicProfileInheritance { .. })
    ));
}

#[path = "cargo_workspace/builds.rs"]
mod builds;

#[test]
fn built_in_tool_apps_and_their_scripts_use_engine_profiles() {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let expected = profiles(engine).unwrap();
    for name in ["acacia-editor-app", "acacia-launcher-app"] {
        let project = engine.join("crates").join(name);
        assert_eq!(root(&project), engine);
        assert_eq!(profiles(&project).unwrap(), expected);
        let manifest = crate::manifest::ProjectManifest::load(&project).unwrap();
        let plugins = crate::native_plugins::resolve_native_plugins(&project, &manifest, None, &|| false).unwrap();
        assert!(
            plugins
                .iter()
                .any(|plugin| plugin.crate_dir.ends_with("assets/scripts/rust"))
        );
        assert!(plugins.iter().all(|plugin| plugin.workspace_root == engine));
    }
}
