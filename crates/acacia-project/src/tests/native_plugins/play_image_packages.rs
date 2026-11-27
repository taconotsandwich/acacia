use super::{EngineSource, ScriptImageMode, render};
use crate::manifest::ProjectManifest;

#[test]
fn play_images_name_the_project_packages_and_their_requirements() {
    for (source, packages) in [
        (
            "[project]\nname = \"timeline-host\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-timeline\"]\n",
            &[
                "editor-package-acacia-animation3d",
                "editor-package-acacia-audio",
                "editor-package-acacia-timeline",
                "editor-package-acacia-tweening",
            ][..],
        ),
        (
            "[project]\nname = \"script-host\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-script-cs\", \"acacia-script-rs\"]\n",
            &[][..],
        ),
    ] {
        let project = ProjectManifest::from_toml(source).unwrap();
        for mode in [ScriptImageMode::Play, ScriptImageMode::Inspection] {
            for tests in [false, true] {
                let (manifest, _) = render(
                    &EngineSource::editor_root().unwrap(),
                    &EngineSource::editor_root().unwrap(),
                    &[],
                    false,
                    mode,
                    tests,
                    &project,
                )
                .unwrap();
                let manifest: toml::Table = toml::from_str(&manifest).unwrap();
                let child = &manifest["dependencies"]["acacia-play-child"];
                assert_eq!(child["default-features"].as_bool(), Some(false));
                let backend = if tests {
                    "project-tests"
                } else {
                    "play-backend"
                };
                let expected: Vec<toml::Value> = if mode == ScriptImageMode::Play {
                    std::iter::once(backend)
                        .chain(["dimension-2d", "dimension-3d"])
                        .chain(packages.iter().copied())
                        .map(Into::into)
                        .collect()
                } else {
                    Vec::new()
                };
                assert_eq!(child["features"].as_array().unwrap(), &expected);
            }
        }
    }
}
