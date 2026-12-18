use super::*;

#[test]
fn both_image_modes_refresh_stale_generated_dependency_locks() {
    if run_in_subprocess() {
        return;
    }
    let project = tempfile::tempdir().unwrap();
    crate::cargo_workspace::write_default(project.path(), &[]).unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = 'lock-refresh'\n[engine]\nversion = '0.1.0'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    for mode in [ScriptImageMode::Play, ScriptImageMode::Inspection] {
        for tests in [ProjectTestImage::None, ProjectTestImage::App, ProjectTestImage::Editor] {
            let options = ProjectImageBuildOptions {
                target: None,
                release: false,
                role: RuntimeRole::Client,
                mode,
                tests,
            };
            let build = ProjectImageBuild::generate(project.path(), &[], options, None, &|| false).unwrap();
            let expected = std::fs::read(build.engine_root.join("Cargo.lock")).unwrap();
            let source = build.root.join("source");
            drop(build);
            std::fs::write(source.join("Cargo.lock"), "stale dependency resolution").unwrap();
            std::fs::remove_file(source.join("engine-lock.sha256")).unwrap();
            let _rebuilt = ProjectImageBuild::generate(project.path(), &[], options, None, &|| false).unwrap();
            assert_eq!(std::fs::read(source.join("Cargo.lock")).unwrap(), expected);
        }
    }
}
