use super::*;

#[test]
fn import_worker_build_is_exact_and_feature_scoped() {
    assert_eq!(
        import_worker_cargo_args(
            true,
            &["acacia-core".to_string(), "acacia-rendering".to_string()]
        ),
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
