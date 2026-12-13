use std::collections::BTreeSet;

use super::{EngineSource, ImageInputs, ProjectImageBuildOptions, ProjectPlayImage, ScriptImageMode, render};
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
                let backend = if tests { "project-tests" } else { "play-backend" };
                let expected: Vec<toml::Value> = if mode == ScriptImageMode::Play {
                    std::iter::once(backend)
                        .chain([
                            "dimension-2d",
                            "dimension-3d",
                            "gamepad",
                            "input-maps",
                            "node-references",
                        ])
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

#[test]
fn child_capability_switch_changes_update_play_and_test_image_fingerprints() {
    let base = "[project]\nname = \"switch-fingerprint\"\n[engine]\nversion = \"0.1.0\"\n\
                [engine.packages]\nenabled = [\"acacia-input\"]\n";
    let manifest = |switches: &str| {
        let body = if switches.is_empty() {
            base.to_owned()
        } else {
            format!("{base}[build.features]\n{switches}\n")
        };
        ProjectManifest::from_toml(&body).unwrap()
    };

    let defaults = manifest("");
    let explicit_node_refs = manifest("node_references = true");
    let variants = [
        ("default", manifest("")),
        ("gamepad-off", manifest("gamepad = false")),
        ("input-maps-off", manifest("input_maps = false")),
        ("node-references-off", manifest("node_references = false")),
        (
            "all-three-off",
            manifest("gamepad = false\ninput_maps = false\nnode_references = false"),
        ),
    ];

    let fingerprint_for = |project: &ProjectManifest, tests: bool| {
        ImageInputs::resolve(
            project,
            crate::native_plugins::TARGET_TRIPLE.to_owned(),
            ProjectImageBuildOptions {
                target: None,
                release: false,
                server: false,
                mode: ScriptImageMode::Play,
                tests,
            },
            project.build.features.play_cargo_features(),
        )
        .unwrap()
        .fingerprint()
        .unwrap()
    };

    assert_eq!(
        ProjectPlayImage::fingerprint(&defaults).unwrap(),
        ProjectPlayImage::fingerprint(&explicit_node_refs).unwrap()
    );
    for tests in [false, true] {
        assert_eq!(
            fingerprint_for(&defaults, tests),
            fingerprint_for(&explicit_node_refs, tests)
        );
        let mut seen = BTreeSet::new();
        for (label, project) in &variants {
            let digest = fingerprint_for(project, tests);
            if !tests {
                assert_eq!(digest, ProjectPlayImage::fingerprint(project).unwrap(), "{label}");
            }
            assert!(
                seen.insert(digest.as_str().to_owned()),
                "tests={tests}: {label} must produce a distinct fingerprint"
            );
        }
        assert_eq!(seen.len(), variants.len());
    }
}
