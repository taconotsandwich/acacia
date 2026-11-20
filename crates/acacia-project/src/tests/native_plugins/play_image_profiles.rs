use super::{EngineSource, ScriptImageMode, render};

#[test]
fn generated_images_use_project_profiles_without_engine_overrides() {
    let project = tempfile::tempdir().unwrap();
    let text = "[workspace]\n[profile.dev]\nopt-level = 2\n[profile.dev.package.acacia-runtime]\nopt-level = 3\n[profile.release]\nlto = \"thin\"\n";
    std::fs::write(project.path().join("Cargo.toml"), text).unwrap();
    let expected: toml::Table = toml::from_str(text).unwrap();
    for mode in [ScriptImageMode::Play, ScriptImageMode::Inspection] {
        let (manifest, _) = render(
            project.path(),
            &EngineSource::editor_root().unwrap(),
            &[],
            false,
            mode,
            false,
            &Default::default(),
        )
        .unwrap();
        let manifest: toml::Table = toml::from_str(&manifest).unwrap();
        assert_eq!(manifest["profile"], expected["profile"]);
    }
}
