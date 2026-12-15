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
fn build_bundle_bins_fails_without_a_manifest() {
    let temp = tempfile::tempdir().unwrap();
    let identity = acacia_engine_identity::compiled();
    let error = build_bundle_bins(temp.path(), false, &[], &[], &[], &[BundleArtifact::Cli], &identity).unwrap_err();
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
