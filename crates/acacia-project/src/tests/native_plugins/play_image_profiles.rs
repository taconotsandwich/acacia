use acacia_asset::RuntimeRole;

use super::{EngineSource, ProjectTestImage, ScriptImageMode, render};

#[test]
fn generated_images_use_project_profiles_without_engine_overrides() {
    let project = tempfile::tempdir().unwrap();
    let engine = EngineSource::editor_root().unwrap();
    let build_script = engine.join("crates/acacia-play-child/build.rs");
    let text = "[workspace]\n[profile.dev]\nopt-level = 2\n[profile.dev.package.acacia-runtime]\nopt-level = 3\n[profile.release]\nlto = \"thin\"\n";
    std::fs::write(project.path().join("Cargo.toml"), text).unwrap();
    let expected: toml::Table = toml::from_str(text).unwrap();
    for mode in [ScriptImageMode::Play, ScriptImageMode::Inspection] {
        let (manifest, _) = render(
            project.path(),
            &engine,
            &[],
            RuntimeRole::Client,
            mode,
            ProjectTestImage::None,
            &Default::default(),
        )
        .unwrap();
        let manifest: toml::Table = toml::from_str(&manifest).unwrap();
        assert_eq!(manifest["profile"], expected["profile"]);
        assert_eq!(manifest["package"]["build"].as_str(), build_script.to_str());
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[test]
#[ignore = "builds and runs a real native script inspection image (nested Cargo)"]
fn inspection_retains_project_script_and_data_records() {
    use super::{ProjectImageBuild, ProjectImageBuildOptions};

    let project = tempfile::tempdir().unwrap();
    let engine = EngineSource::editor_root().unwrap();
    crate::cargo_workspace::write_default(project.path(), &["scripts"]).unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        r#"[project]
name = "inspection-retention"
[engine]
version = "0.1.0"
[engine.packages]
enabled = ["acacia-script-rs"]
[native_plugins]
game = { path = "scripts", importers = false }
"#,
    )
    .unwrap();
    std::fs::create_dir_all(project.path().join("scripts/src")).unwrap();
    let api_path = serde_json::to_string(&engine.join("crates/acacia-script-rs")).unwrap();
    std::fs::write(
        project.path().join("scripts/Cargo.toml"),
        format!(
            r#"[package]
name = "inspection-retention-fixture"
version = "0.0.0"
edition = "2021"
[lib]
crate-type = ["rlib"]
[dependencies]
acacia-script-rs = {{ path = {api_path}, default-features = false, features = ["std", "plugin"] }}
"#
        ),
    )
    .unwrap();
    std::fs::write(
        project.path().join("scripts/src/lib.rs"),
        r#"use acacia_script_rs::script::{data, script};

#[script]
#[derive(Clone, Default)]
struct Gameplay {
    #[field]
    count: i32,
}

#[data]
#[derive(Default)]
struct Settings {
    #[field]
    enabled: bool,
}
"#,
    )
    .unwrap();

    let deadline = None;
    let target = if cfg!(target_os = "windows") {
        "x86_64-pc-windows-gnu".to_owned()
    } else {
        super::super::rustc_host_target(deadline, &|| false).unwrap()
    };
    let manifest = crate::manifest::ProjectManifest::load(project.path()).unwrap();
    let plugins = super::super::resolve_native_plugins_for_target(
        project.path(),
        &manifest,
        &target,
        RuntimeRole::Client,
        deadline,
        &|| false,
    )
    .unwrap();
    let build = ProjectImageBuild::generate(
        project.path(),
        &plugins,
        ProjectImageBuildOptions {
            target: Some(&target),
            release: false,
            role: RuntimeRole::Client,
            mode: ScriptImageMode::Inspection,
            tests: ProjectTestImage::App,
        },
        deadline,
        &|| false,
    )
    .unwrap();
    let mut command = build.command().unwrap();
    #[cfg(target_os = "windows")]
    {
        use crate::toolchain::resolve_mingw_tool;
        command.env(
            "CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER",
            resolve_mingw_tool("x86_64-w64-mingw32-gcc").unwrap(),
        );
        for (key, tool) in [
            ("CC_x86_64_pc_windows_gnu", "x86_64-w64-mingw32-gcc"),
            ("CXX_x86_64_pc_windows_gnu", "x86_64-w64-mingw32-g++"),
            ("AR_x86_64_pc_windows_gnu", "x86_64-w64-mingw32-ar"),
        ] {
            command.env(key, resolve_mingw_tool(tool).unwrap());
        }
    }
    let output = acacia_process_supervisor::run_captured(
        &mut command,
        "build script inspection retention fixture",
        deadline,
        &|| false,
    )
    .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let image = build.publish(deadline, &|| false).unwrap();
    let document: acacia_script_manifest::ScriptManifestJson =
        serde_json::from_slice(&std::fs::read(image.manifest).unwrap()).unwrap();
    let script = document
        .scripts
        .iter()
        .find(|script| script.name == "inspection_retention_fixture::Gameplay")
        .expect("inspection must retain the project's script record");
    assert_eq!(script.fields.len(), 1);
    assert_eq!(script.fields[0].name, "count");
    let data = document
        .data
        .iter()
        .find(|data| data.name == "inspection_retention_fixture::Settings")
        .expect("inspection must retain the project's data record");
    assert_eq!(data.fields.len(), 1);
    assert_eq!(data.fields[0].name, "enabled");
}
