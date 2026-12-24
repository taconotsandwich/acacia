use super::*;

#[test]
fn play_child_build_is_exact_and_feature_scoped() {
    assert_eq!(
        play_child_cargo_args(
            true,
            &[
                "play-backend".to_string(),
                "editor-package-acacia-editor".to_string(),
                "editor-package-acacia-rendering2d".to_string(),
            ],
        ),
        vec![
            "build",
            "-p",
            "acacia-play-child",
            "--bin",
            "acacia-play-child",
            "--no-default-features",
            "--features",
            "play-backend,editor-package-acacia-editor,editor-package-acacia-rendering2d",
            "--release",
        ]
    );
}

#[test]
fn import_worker_build_is_exact_and_feature_scoped() {
    assert_eq!(
        import_worker_cargo_args(true, &["acacia-core".to_string(), "acacia-rendering".to_string()]),
        vec![
            "build",
            "-p",
            "acacia-import",
            "--bin",
            "acacia-import-worker",
            "--no-default-features",
            "--release",
            "--features",
            "import-worker,acacia-core,acacia-rendering",
        ]
    );
}

#[test]
fn test_runtime_build_takes_the_selection_and_the_test_fixtures() {
    assert_eq!(
        test_runtime_cargo_args(true, &["scripting".to_string(), "acacia-ui".to_string()]),
        vec![
            "build",
            "-p",
            "acacia-runtime-cdylib",
            "--lib",
            "--release",
            "--features",
            "acacia-runtime/scripting,acacia-runtime/acacia-ui,acacia-runtime/test-fixtures",
        ]
    );
    assert_eq!(
        test_runtime_cargo_args(false, &[]),
        vec![
            "build",
            "-p",
            "acacia-runtime-cdylib",
            "--lib",
            "--features",
            "acacia-runtime/test-fixtures",
        ]
    );
}

#[test]
fn import_worker_cargo_args_deduplicates_features_keeping_import_worker_first() {
    assert_eq!(
        import_worker_cargo_args(
            false,
            &[
                "acacia-core".to_string(),
                "import-worker".to_string(),
                "scripting-rs".to_string(),
                "acacia-core".to_string(),
                "scripting-rs".to_string(),
                "acacia-ui".to_string(),
            ],
        ),
        vec![
            "build",
            "-p",
            "acacia-import",
            "--bin",
            "acacia-import-worker",
            "--no-default-features",
            "--features",
            "import-worker,acacia-core,scripting-rs,acacia-ui",
        ]
    );
}

#[test]
fn build_bundle_bins_fails_without_a_manifest() {
    let temp = tempfile::tempdir().unwrap();
    let identity = acacia_engine_identity::compiled();
    let output = temp.path().join("target");
    let workspace = acacia_dev_support::workspace_root().unwrap();
    let plan = super::super::plan::prepare_bundle_plan(&workspace, &output, "test-core", "core").unwrap();
    assert!(plan.artifacts.contains(&BundleArtifact::Cli));
    let error = build_bundle_bins(temp.path(), &output, false, &plan, &identity).unwrap_err();
    assert!(
        matches!(
            error,
            BundleError::NonZeroExit {
                ref program,
                ref args,
                ..
            } if program == "cargo" && args.first().map(String::as_str) == Some("build")
        ),
        "{error}"
    );
}

#[test]
fn cargo_clean_fails_without_a_manifest() {
    let temp = tempfile::tempdir().unwrap();
    let error = run_engine_cargo_clean(temp.path(), &temp.path().join("target"), "acacia-cli").unwrap_err();
    assert!(
        matches!(
            error,
            BundleError::NonZeroExit {
                ref program,
                ref args,
                ..
            } if program == "cargo" && args == &["clean", "-p", "acacia-cli"]
        ),
        "{error}"
    );
}

#[test]
fn target_dir_is_the_output_root_unless_cargo_target_dir_names_one() {
    let root = Path::new("/engine");
    let output = Path::new("/cache/engine/0123456789abcdef");

    assert_eq!(target_dir_from(root, output, None), output);
    assert_eq!(
        target_dir_from(root, output, Some("/builds/target".into())),
        Path::new("/builds/target")
    );
    assert_eq!(
        target_dir_from(root, output, Some("out/target".into())),
        root.join("out/target")
    );
}

#[test]
fn engine_cargo_runs_in_the_source_and_writes_to_the_target_dir() {
    let root = Path::new("/engine");
    let output = Path::new("/cache/engine/0123456789abcdef");
    let command = engine_cargo(root, output);

    assert_eq!(command.get_program(), "cargo");
    assert_eq!(command.get_current_dir(), Some(root));
    let target_dir = command
        .get_envs()
        .find_map(|(key, value)| (key == "CARGO_TARGET_DIR").then_some(value))
        .flatten();
    assert_eq!(target_dir, Some(cargo_target_dir(root, output).as_os_str()));
}
