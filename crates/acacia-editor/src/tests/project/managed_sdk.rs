#[test]
fn run_build_scripts_rejects_rust_only_project_before_scaffolding() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("rust-only-project");
    std::fs::create_dir_all(&project_dir).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "rust-only-project"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let result = run_build_scripts_blocking(
        &BuildScriptsParams {
            project_dir: project_dir.clone(),
            role: RuntimeRole::Client,
        },
        &BuildCancelHandle::new(),
        |stage| panic!("a refused build reported {stage}"),
    );

    assert!(matches!(
        result,
        Err(EditorProjectError::EnginePackageDisabled("acacia-script-cs"))
    ));
    assert!(!project_dir.join("global.json").exists());
    assert!(!project_dir.join("assets/scripts/csharp").exists());
    assert!(!acacia_paths::project_cache_dir(&project_dir).exists());
}
