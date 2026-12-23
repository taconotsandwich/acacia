use acacia_asset::RuntimeRole;
use acacia_engine_packages::server_runtime_cargo_features_for_package;

use super::{ProjectImageBuild, ProjectImageBuildOptions, ProjectTestImage, ScriptImageMode, render};
use crate::manifest::{BuildFeaturesSection, BuildSection, ProjectManifest};

#[test]
fn project_backend_flags_reach_the_generated_app_runtime() {
    let project = tempfile::tempdir().unwrap();
    crate::cargo_workspace::write_default(project.path(), &[]).unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"audio-host\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-audio\"]\n[build.features]\naudio_jack = true\naudio_pipewire = true\naudio_pulseaudio = true\n",
    ).unwrap();
    for tests in [ProjectTestImage::None, ProjectTestImage::App, ProjectTestImage::Editor] {
        let image = ProjectImageBuild::generate(
            project.path(),
            &[],
            ProjectImageBuildOptions {
                target: None,
                release: false,
                role: RuntimeRole::Client,
                mode: ScriptImageMode::Play,
                tests,
            },
            None,
            &|| false,
        )
        .unwrap();
        let manifest: toml::Table =
            toml::from_str(&std::fs::read_to_string(image.root.join("source/Cargo.toml")).unwrap()).unwrap();
        let runtime = &manifest["dependencies"]["acacia-runtime"];
        assert_eq!(runtime["default-features"].as_bool(), Some(false));
        let mut expected = BuildFeaturesSection::default().play_cargo_features();
        expected.extend(["audio-jack", "audio-pipewire", "audio-pulseaudio"]);
        expected.sort_unstable();
        assert_eq!(
            runtime["features"].as_array().unwrap(),
            &expected.into_iter().map(toml::Value::from).collect::<Vec<_>>()
        );
        assert!(std::path::Path::new(runtime["path"].as_str().unwrap()).is_dir());
    }
}

#[test]
fn backend_selection_does_not_expand_inspection_images() {
    for audio_asio in [false, true] {
        let project = ProjectManifest {
            build: BuildSection {
                features: BuildFeaturesSection {
                    audio_asio,
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        };
        for mode in [ScriptImageMode::Play, ScriptImageMode::Inspection] {
            for role in [RuntimeRole::Client, RuntimeRole::Server] {
                for tests in [ProjectTestImage::None, ProjectTestImage::App, ProjectTestImage::Editor] {
                    let (manifest, _) = render(
                        &super::EngineSource::editor_root().unwrap(),
                        &crate::native_plugins::play_image::EngineSource::editor_root().unwrap(),
                        &[],
                        role,
                        mode,
                        tests,
                        &project,
                    )
                    .unwrap();
                    let manifest: toml::Table = toml::from_str(&manifest).unwrap();
                    let runtime = manifest["dependencies"].get("acacia-runtime");
                    assert_eq!(runtime.is_some(), mode == ScriptImageMode::Play);
                    if let Some(runtime) = runtime {
                        let mut expected = BuildFeaturesSection::default().play_cargo_features();
                        if role.is_server() {
                            let packages = project.resolve_engine_packages().unwrap();
                            for package in packages.enabled() {
                                for feature in server_runtime_cargo_features_for_package(package) {
                                    if !expected.contains(feature) {
                                        expected.push(feature);
                                    }
                                }
                            }
                            expected.push("server");
                        } else if audio_asio {
                            expected.push("audio-asio");
                            expected.sort_unstable();
                        }
                        assert_eq!(
                            runtime["features"].as_array().unwrap(),
                            &expected.into_iter().map(toml::Value::from).collect::<Vec<_>>(),
                        );
                    }
                }
            }
        }
    }
}
