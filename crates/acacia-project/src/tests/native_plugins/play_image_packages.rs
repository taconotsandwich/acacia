use std::collections::BTreeSet;

use acacia_asset::RuntimeRole;
use acacia_engine_packages::{engine_packages_for_role, server_runtime_cargo_features_for_package};

use super::{
    EngineSource, ImageInputs, ProjectImageBuildOptions, ProjectPlayImage, ProjectTestImage, ScriptImageMode, render,
};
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
            for tests in [ProjectTestImage::None, ProjectTestImage::App, ProjectTestImage::Editor] {
                let (manifest, _) = render(
                    &EngineSource::editor_root().unwrap(),
                    &EngineSource::editor_root().unwrap(),
                    &[],
                    RuntimeRole::Client,
                    mode,
                    tests,
                    &project,
                )
                .unwrap();
                let manifest: toml::Table = toml::from_str(&manifest).unwrap();
                let child = &manifest["dependencies"]["acacia-play-child"];
                assert_eq!(child["default-features"].as_bool(), Some(false));
                let backend = tests.child_backend_feature();
                let expected: Vec<toml::Value> = if mode == ScriptImageMode::Play {
                    std::iter::once(backend)
                        .chain([
                            "dimension-2d",
                            "dimension-3d",
                            "gamepad",
                            "input-maps",
                            "node-references",
                            "presentation",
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

/// A project of both roles: networking and a Rust script host run in each, the
/// HTTP server only in a server, and the tilemap pulls rendering in for a
/// client.
const BOTH_ROLES: &str = "[project]\nname = \"both-roles\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\n\
    enabled = [\"acacia-http-server\", \"acacia-networking\", \"acacia-script-rs\", \"acacia-tilemap\"]\n";

/// The generated manifest's dependencies and the `main.rs` of a role's image.
fn role_image(project: &ProjectManifest, role: RuntimeRole, mode: ScriptImageMode) -> (toml::Table, String) {
    let root = EngineSource::editor_root().unwrap();
    let (manifest, main) = render(&root, &root, &[], role, mode, ProjectTestImage::None, project).unwrap();
    let mut manifest: toml::Table = toml::from_str(&manifest).unwrap();
    let Some(toml::Value::Table(dependencies)) = manifest.remove("dependencies") else {
        panic!("the image declares its dependencies in a table");
    };
    (dependencies, main)
}

fn features(dependency: &toml::Value) -> Vec<&str> {
    dependency["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|feature| feature.as_str().unwrap())
        .collect()
}

#[test]
fn a_client_image_links_the_presentation_and_editor_packages_and_names_its_role() {
    let project = ProjectManifest::from_toml(BOTH_ROLES).unwrap();
    let (dependencies, main) = role_image(&project, RuntimeRole::Client, ScriptImageMode::Play);

    let child = features(&dependencies["acacia-play-child"]);
    assert_eq!(
        child[..7],
        [
            "play-backend",
            "dimension-2d",
            "dimension-3d",
            "gamepad",
            "input-maps",
            "node-references",
            "presentation",
        ]
    );
    for package in ["editor-package-acacia-networking", "editor-package-acacia-tilemap"] {
        assert!(child[7..].contains(&package), "{child:?}");
    }
    let switches = project.build.features.play_cargo_features();
    assert_eq!(features(&dependencies["acacia-runtime"]), switches);

    let packages = engine_packages_for_role(&project.resolve_engine_packages().unwrap(), false);
    for package in [
        "acacia-networking",
        "acacia-rendering",
        "acacia-rendering2d",
        "acacia-tilemap",
    ] {
        assert!(packages.iter().any(|linked| linked == package), "{packages:?}");
    }
    assert!(!packages.iter().any(|linked| linked == "acacia-http-server"));
    assert!(
        main.contains(&format!("acacia_play_child::PlayImage::Client(&{packages:?})")),
        "{main}"
    );
}

/// The features of a built server come from the same rule: `acacia build` takes
/// `server_runtime_cargo_features_for_package` of every enabled package, then
/// `server`.
#[test]
fn a_server_image_links_the_packages_and_runtime_features_of_a_built_server() {
    let project = ProjectManifest::from_toml(BOTH_ROLES).unwrap();
    let (dependencies, main) = role_image(&project, RuntimeRole::Server, ScriptImageMode::Play);

    assert_eq!(
        features(&dependencies["acacia-play-child"]),
        [
            "play-backend",
            "dimension-2d",
            "dimension-3d",
            "gamepad",
            "input-maps",
            "node-references",
        ]
    );

    let runtime = &dependencies["acacia-runtime"];
    assert_eq!(runtime["default-features"].as_bool(), Some(false));
    let switches = project.build.features.play_cargo_features();
    let runtime = features(runtime);
    let (own, packages) = runtime.split_at(switches.len());
    assert_eq!(own, switches);
    assert_eq!(
        packages,
        [
            "acacia-core",
            "acacia-http-server",
            "acacia-networking",
            "scripting-rs",
            "internal-server-tilemap",
            "server",
        ]
    );
    let enabled = project.resolve_engine_packages().unwrap();
    let mut built: Vec<_> = enabled
        .enabled()
        .iter()
        .flat_map(|package| server_runtime_cargo_features_for_package(package))
        .copied()
        .collect();
    built.push("server");
    assert_eq!(packages, built);

    let linked = [
        "acacia-core",
        "acacia-http",
        "acacia-http-server",
        "acacia-networking",
        "acacia-script-rs",
        "acacia-tilemap",
    ];
    assert_eq!(engine_packages_for_role(&enabled, true), linked);
    assert!(
        main.contains(&format!("acacia_play_child::PlayImage::Server(&{linked:?})")),
        "{main}"
    );
}

/// An inspection image renders script manifests and plays nothing.
#[test]
fn an_inspection_image_names_its_role_and_links_no_package() {
    let project = ProjectManifest::from_toml(BOTH_ROLES).unwrap();
    for (role, image) in [(RuntimeRole::Client, "Client"), (RuntimeRole::Server, "Server")] {
        let (dependencies, main) = role_image(&project, role, ScriptImageMode::Inspection);
        assert!(features(&dependencies["acacia-play-child"]).is_empty());
        assert!(!dependencies.contains_key("acacia-runtime"));
        assert!(
            main.contains(&format!("acacia_play_child::PlayImage::{image}(&[])")),
            "{main}"
        );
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

    let fingerprint_for = |project: &ProjectManifest, tests: ProjectTestImage| {
        ImageInputs::resolve(
            project,
            crate::native_plugins::TARGET_TRIPLE.to_owned(),
            ProjectImageBuildOptions {
                target: None,
                release: false,
                role: RuntimeRole::Client,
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
    let mut across_modes = BTreeSet::new();
    for tests in [ProjectTestImage::None, ProjectTestImage::App, ProjectTestImage::Editor] {
        assert_eq!(
            fingerprint_for(&defaults, tests),
            fingerprint_for(&explicit_node_refs, tests)
        );
        assert!(
            across_modes.insert(fingerprint_for(&defaults, tests).as_str().to_owned()),
            "tests={tests:?} must produce a distinct fingerprint across image kinds"
        );
        let mut seen = BTreeSet::new();
        for (label, project) in &variants {
            let digest = fingerprint_for(project, tests);
            if tests == ProjectTestImage::None {
                assert_eq!(digest, ProjectPlayImage::fingerprint(project).unwrap(), "{label}");
            }
            assert!(
                seen.insert(digest.as_str().to_owned()),
                "tests={tests:?}: {label} must produce a distinct fingerprint"
            );
        }
        assert_eq!(seen.len(), variants.len());
    }
    assert_eq!(across_modes.len(), 3);
}
