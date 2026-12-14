use super::*;

fn boot_info(packages: &[&str]) -> AppBootInfo {
    AppBootInfo {
        data_dir: "data".into(),
        startup_world: Some("assets/start.acacia".into()),
        startup_node_bin: None,
        engine_identity: serde_json::from_value(serde_json::json!({
            "version": "test",
            "commit": "0000000000000000000000000000000000000000",
            "dirty": false
        }))
        .unwrap(),
        engine_packages: packages.iter().map(|name| (*name).to_owned()).collect(),
    }
}

fn sample_descriptor() -> TestDescriptor {
    let valid = serde_json::json!({
        "id": "Cases.Move",
        "name": "Move",
        "language": "csharp",
        "source": {"file": "Cases.cs", "line": 12},
        "options": {"max_frames": 60}
    });
    crate::parse_managed_discovery(&serde_json::json!({"tests": [valid]}).to_string())
        .unwrap()
        .pop()
        .unwrap()
}

#[test]
fn discover_managed_tests_gates_discovery_on_loaded_flag() {
    let expected = vec![sample_descriptor()];
    let mut called = false;
    let skipped = discover_managed_tests(false, || {
        called = true;
        Ok(expected.clone())
    })
    .unwrap();
    assert!(!called);
    assert!(skipped.is_empty());

    let mut discovered_called = false;
    let discovered = discover_managed_tests(true, || {
        discovered_called = true;
        Ok(expected.clone())
    })
    .unwrap();
    assert!(discovered_called);
    assert_eq!(discovered, expected);
}

#[test]
fn preflight_rendering_capabilities_depend_on_compiled_feature_and_presentation() {
    let info = boot_info(&["acacia-core", "acacia-rendering", "acacia-input", "acacia-ui"]);
    let rendering_features = CompiledFeatures {
        rendering: true,
        native: true,
        input: true,
        ui: true,
    };
    let headless_off_features = CompiledFeatures {
        rendering: false,
        native: false,
        input: false,
        ui: false,
    };

    for capability in ["offscreen", "render.capture", "snapshots.image"] {
        let offscreen = TestOptions {
            fixture: "assets/start.acacia".into(),
            presentation: TestPresentation::Offscreen,
            requires: vec![capability.into()],
            ..Default::default()
        };
        preflight_with_features(&info, &offscreen, false, rendering_features).unwrap();
        assert_eq!(
            preflight_with_features(&info, &offscreen, false, headless_off_features)
                .unwrap_err()
                .kind,
            FailureKind::Capability
        );

        let headless = TestOptions {
            fixture: "assets/start.acacia".into(),
            presentation: TestPresentation::Headless,
            requires: vec![capability.into()],
            ..Default::default()
        };
        assert_eq!(
            preflight_with_features(&info, &headless, false, rendering_features)
                .unwrap_err()
                .kind,
            FailureKind::Capability
        );
        assert_eq!(
            preflight_with_features(&info, &headless, false, headless_off_features)
                .unwrap_err()
                .kind,
            FailureKind::Capability
        );
    }

    let extra = TestOptions {
        fixture: "assets/start.acacia".into(),
        presentation: TestPresentation::Headless,
        requires: vec!["rust".into(), "input".into(), "ui".into(), "headless".into()],
        ..Default::default()
    };
    preflight_with_features(&info, &extra, false, rendering_features).unwrap();
    for requirement in ["rust", "input", "ui"] {
        let missing = TestOptions {
            fixture: "assets/start.acacia".into(),
            requires: vec![requirement.into()],
            ..Default::default()
        };
        assert_eq!(
            preflight_with_features(&info, &missing, false, headless_off_features)
                .unwrap_err()
                .kind,
            FailureKind::Capability
        );
    }
}

#[test]
fn preflight_grants_host_capabilities_and_refuses_packages_the_image_lacks() {
    let info = boot_info(&["acacia-core"]);
    let features = CompiledFeatures {
        rendering: true,
        native: true,
        input: true,
        ui: true,
    };
    for requirement in ["player", "app", "clock.frame", "clock.fixed", "logs", "snapshots"] {
        let host = TestOptions {
            fixture: "assets/start.acacia".into(),
            requires: vec![requirement.into()],
            ..Default::default()
        };
        preflight_with_features(&info, &host, false, features).unwrap();
    }

    let offscreen = TestOptions {
        fixture: "assets/start.acacia".into(),
        presentation: TestPresentation::Offscreen,
        ..Default::default()
    };
    assert_eq!(
        preflight_with_features(&info, &offscreen, false, features)
            .unwrap_err()
            .kind,
        FailureKind::Capability
    );
    for requirement in ["input", "ui", "physics2d", "physics3d"] {
        let missing = TestOptions {
            fixture: "assets/start.acacia".into(),
            requires: vec![requirement.into()],
            ..Default::default()
        };
        assert_eq!(
            preflight_with_features(&info, &missing, false, features)
                .unwrap_err()
                .kind,
            FailureKind::Capability
        );
    }
}

#[test]
fn managed_host_loaded_is_false_without_a_managed_runtime() {
    assert!(!managed_host_loaded(&World::new()));
}
