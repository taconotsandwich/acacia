use super::EngineSource;
use super::{ScriptImageMode, inherit_profiles, render};

#[test]
fn rendered_inspection_keeps_shared_profiles_and_omits_runtime_overrides() {
    let (play, _) = render(
        &EngineSource::editor_root().unwrap(),
        &[],
        false,
        ScriptImageMode::Play,
        false,
        &Default::default(),
    )
    .unwrap();
    let (inspection, _) = render(
        &EngineSource::editor_root().unwrap(),
        &[],
        false,
        ScriptImageMode::Inspection,
        false,
        &Default::default(),
    )
    .unwrap();
    let play: toml::Table = toml::from_str(&play).unwrap();
    let inspection: toml::Table = toml::from_str(&inspection).unwrap();
    let play_packages = play["profile"]["dev"]["package"].as_table().unwrap();
    let inspection_packages = inspection["profile"]["dev"]["package"].as_table().unwrap();
    assert!(play_packages.keys().any(|name| name != "*"));
    assert_eq!(inspection_packages.len(), 1);
    assert_eq!(inspection_packages["*"], play_packages["*"]);
    assert_eq!(inspection["profile"]["release"], play["profile"]["release"]);
}

#[test]
fn inspection_inherits_general_profiles_without_runtime_package_overrides() {
    let workspace: toml::Table = toml::from_str(
        r#"
[profile.dev]
debug = 1
[profile.dev.package."*"]
opt-level = 2
[profile.dev.package.runtime]
opt-level = 3
[profile.release]
lto = "thin"
[profile.release.package.runtime]
codegen-units = 1
[profile.inspection]
inherits = "dev"
[profile.inspection.package."*"]
debug = 0
[profile.inspection.package.another_runtime]
opt-level = 3
"#,
    )
    .unwrap();
    let expected_inspection: toml::Table = toml::from_str(
        r#"
[profile.dev]
debug = 1
[profile.dev.package."*"]
opt-level = 2
[profile.release]
lto = "thin"
[profile.release.package]
[profile.inspection]
inherits = "dev"
[profile.inspection.package."*"]
debug = 0
"#,
    )
    .unwrap();
    for mode in [ScriptImageMode::Play, ScriptImageMode::Inspection] {
        let mut manifest = toml::Table::new();
        inherit_profiles(&mut manifest, &workspace, mode);
        let expected = match mode {
            ScriptImageMode::Play => &workspace,
            ScriptImageMode::Inspection => &expected_inspection,
        };
        assert_eq!(&manifest, expected);
    }
    assert_eq!(
        workspace["profile"]["dev"]["package"]["runtime"]["opt-level"].as_integer(),
        Some(3)
    );
}

#[test]
fn a_workspace_without_profiles_adds_no_profile_overrides() {
    for mode in [ScriptImageMode::Play, ScriptImageMode::Inspection] {
        let mut manifest = toml::Table::new();
        manifest.insert("workspace".into(), toml::Table::new().into());
        let expected = manifest.clone();
        inherit_profiles(&mut manifest, &toml::Table::new(), mode);
        assert_eq!(manifest, expected);
    }
}
