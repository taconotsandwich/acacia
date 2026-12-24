use super::*;

fn workspace_profile_root() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    editor_build_profile_root(&root)
}

#[test]
fn cli_features_include_import_and_select_lighting_and_editor_independently() {
    let cases: [(&[&str], bool, bool); 4] = [
        (&[], false, false),
        (&["acacia-rendering3d"], true, false),
        (&["acacia-editor"], false, true),
        (&["acacia-editor", "acacia-rendering3d"], true, true),
    ];

    for (requested, lighting, editor) in cases {
        let packages = resolve_editor_engine_packages(requested.iter().copied()).unwrap();
        let mut expected = vec!["build".to_string(), "run".to_string(), "test".to_string()];
        if lighting {
            expected.push("lighting".to_string());
        }
        expected.extend(cargo_features_for_packages(CargoFeatureContext::Cli, &packages));
        expected.push("import".to_string());
        if editor {
            expected.push("editor".to_string());
        }

        assert_eq!(cli_cargo_features_for_packages(&packages), expected);
    }
}

#[test]
fn play_child_features_include_backend_and_package_features() {
    let packages = resolve_editor_engine_packages(["acacia-rendering2d"]).unwrap();
    let mut expected = ["play-backend", "gamepad", "input-maps", "node-references"]
        .map(str::to_string)
        .to_vec();
    expected.extend(cargo_features_for_packages(CargoFeatureContext::PlayChild, &packages));
    expected.push("presentation".to_string());

    expected.extend(
        [
            "async-loading",
            "audio-analysis",
            "audio-convolution",
            "audio-flac",
            "audio-mp3",
            "audio-opus",
            "audio-qoa",
            "audio-vorbis",
            "audio-wav",
            "concurrent-registry",
            "gamepad",
            "input-maps",
            "lockfree-handles",
            "node-references",
            "parallel",
            "runtime-codecs",
            "submit-validation",
        ]
        .map(|feature| format!("acacia-runtime/{feature}")),
    );

    assert_eq!(play_child_cargo_features_for_packages(&packages), expected);
}

#[test]
fn exact_profile_wins_before_canonical_package_lookup() {
    let selection = resolve_bundle_selector(&workspace_profile_root(), "core").unwrap();
    let plan = selection.plan;

    assert_eq!(selection.source, BuildSelectorSource::Profile);
    assert_eq!(selection.canonical_selector, "core");
    assert_eq!(plan.source, "profile");
    assert_eq!(plan.mode, "core");
    assert_eq!(plan.profile_name.as_deref(), Some("Core"));
}

#[test]
fn canonical_package_selector_uses_minimal_transitive_closure() {
    let selection = resolve_bundle_selector(&workspace_profile_root(), "acacia-ui").unwrap();
    let plan = selection.plan;

    assert_eq!(selection.source, BuildSelectorSource::Package);
    assert_eq!(selection.canonical_selector, "acacia-ui");
    assert_eq!(plan.source, "package");
    assert_eq!(plan.mode, "custom");
    assert_eq!(plan.packages.requested(), &["acacia-ui".to_string()]);
    assert_eq!(
        plan.packages.enabled(),
        &[
            "acacia-core".to_string(),
            "acacia-input".to_string(),
            "acacia-rendering".to_string(),
            "acacia-ui".to_string(),
            "acacia-window".to_string(),
        ]
    );
    assert!(!plan.packages.contains("acacia-editor"));
}

#[test]
fn short_package_selector_is_rejected() {
    let error = resolve_bundle_selector(&workspace_profile_root(), "ui").unwrap_err();
    assert!(
        matches!(
            error,
            BundleError::UnknownSelector {
                ref selector,
                ref packages,
                ..
            } if selector == "ui" && packages.contains(&"acacia-ui")
        ),
        "{error}"
    );
    assert!(matches!(
        resolve_bundle_selector(&workspace_profile_root(), " acacia-ui"),
        Err(BundleError::BuildProfile(EditorBuildProfileError::InvalidId(ref id))) if id == " acacia-ui"
    ));
}

#[test]
fn required_package_is_a_valid_fallback_without_a_matching_profile() {
    let temp = tempfile::tempdir().unwrap();

    let selection = resolve_bundle_selector(temp.path(), "acacia-core").unwrap();
    let plan = selection.plan;

    assert_eq!(selection.source, BuildSelectorSource::Package);
    assert_eq!(selection.canonical_selector, "acacia-core");
    assert_eq!(plan.source, "package");
    assert_eq!(plan.packages.enabled(), &["acacia-core".to_string()]);
}

#[test]
fn unknown_selector_lists_profiles_and_packages() {
    let err = resolve_bundle_selector(&workspace_profile_root(), "not-real").unwrap_err();
    assert!(
        matches!(
            err,
            BundleError::UnknownSelector {
                ref selector,
                profiles: Some(ref profiles),
                ref packages,
            } if selector == "not-real"
                && profiles.iter().any(|profile| profile == "full")
                && packages.contains(&"acacia-ui")
        ),
        "{err}"
    );
}

#[test]
fn custom_profile_file_and_package_list_use_the_same_resolved_build_plan() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("custom.toml");
    std::fs::write(
        &path,
        format!(
            "schema = {}\nid = \"custom\"\nname = \"Custom\"\npackages = [\"acacia-rendering2d\", \"acacia-input\"]\n",
            acacia_engine_packages::EDITOR_BUILD_PROFILE_SCHEMA
        ),
    )
    .unwrap();
    let from_file = resolve_bundle_selector(temp.path(), path.to_str().unwrap()).unwrap();
    let from_list = resolve_bundle_selector(temp.path(), "acacia-rendering2d,acacia-input").unwrap();
    assert_eq!(from_file.source, BuildSelectorSource::Profile);
    assert_eq!(from_list.source, BuildSelectorSource::Custom);
    assert_eq!(from_file.plan.packages, from_list.plan.packages);
    assert!(!from_file.plan.packages.contains("acacia-navigation2d"));
    assert!(!from_file.plan.packages.contains("acacia-navigation3d"));
}

#[test]
fn headless_selections_without_script_rs_omit_scripting_rs() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let output = tempfile::tempdir().unwrap();
    for selector in ["core", "acacia-ui", "acacia-rendering2d"] {
        let plan = prepare_bundle_plan(&root, output.path(), &format!("test-headless-{selector}"), selector).unwrap();
        assert!(
            !super::super::requires_headed_app(&plan.artifacts),
            "{selector} should be headless"
        );
        assert!(
            !plan.import_features.iter().any(|feature| feature == "scripting-rs"),
            "{selector}: headless import_features must omit scripting-rs, got {:?}",
            plan.import_features
        );
        assert!(
            !plan
                .resolved_packages
                .iter()
                .any(|package| package == "acacia-script-rs"),
            "{selector}: headless resolved_packages must omit acacia-script-rs, got {:?}",
            plan.resolved_packages
        );
    }

    // The `headless` profile expands `*` (every non-editor package), so it is
    // CLI-only while intentionally carrying `acacia-script-rs`.
    let headless = prepare_bundle_plan(&root, output.path(), "test-headless-profile", "headless").unwrap();
    assert!(!super::super::requires_headed_app(&headless.artifacts));
    assert!(headless.resolved_packages.iter().any(|p| p == "acacia-script-rs"));
    assert!(headless.import_features.iter().any(|f| f == "scripting-rs"));
}

#[test]
fn the_test_runtime_takes_the_runtime_features_of_the_selection() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let output = tempfile::tempdir().unwrap();
    let plan = prepare_bundle_plan(
        &root,
        output.path(),
        "test-runtime-features",
        "acacia-script-cs,acacia-ui",
    )
    .unwrap();
    for feature in ["scripting", "acacia-ui"] {
        assert!(
            plan.runtime_features.iter().any(|planned| planned == feature),
            "{feature} in {:?}",
            plan.runtime_features
        );
    }
    assert!(
        !plan
            .runtime_features
            .iter()
            .any(|planned| planned == "acacia-rendering3d"),
        "{:?}",
        plan.runtime_features
    );
}

#[test]
fn wide_selections_produce_no_duplicate_import_features_or_cargo_args() {
    use std::collections::BTreeSet;

    let root = acacia_dev_support::workspace_root().unwrap();
    let output = tempfile::tempdir().unwrap();
    for selector in ["full", "acacia-editor,acacia-script-rs"] {
        let plan = prepare_bundle_plan(&root, output.path(), &format!("test-wide-{selector}"), selector).unwrap();
        let unique_plan: BTreeSet<&str> = plan.import_features.iter().map(String::as_str).collect();
        assert_eq!(
            unique_plan.len(),
            plan.import_features.len(),
            "{selector}: duplicate import_features: {:?}",
            plan.import_features
        );

        let args = super::super::cargo::import_worker_cargo_args(false, &plan.import_features);
        let features_pos = args.iter().position(|arg| arg == "--features").unwrap();
        let feature_list: Vec<&str> = args[features_pos + 1].split(',').collect();
        let unique_args: BTreeSet<&str> = feature_list.iter().copied().collect();
        assert_eq!(
            unique_args.len(),
            feature_list.len(),
            "{selector}: duplicate import-worker cargo features: {feature_list:?}"
        );
    }
}
