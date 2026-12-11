use super::*;

#[test]
fn rewrite_step_scopes_build_run_editor_shaders_and_editor_manifest_under_narrow_profiles() {
    let inventory = workspace_inventory();
    let two_d = bundled("2d");
    let full = bundled("full");

    for (step_id, package, context) in [
        ("fast.build-tests", "acacia-build", CargoFeatureContext::Build),
        ("breadth.acacia-run", "acacia-run", CargoFeatureContext::Run),
        (
            "breadth.acacia-editor-shaders",
            "acacia-editor-shaders",
            CargoFeatureContext::EditorShaders,
        ),
        (
            "breadth.acacia-editor-manifest",
            "acacia-editor-manifest",
            CargoFeatureContext::EditorManifest,
        ),
    ] {
        let mut step = catalog_step(
            step_id,
            Some("libtest"),
            &["cargo", "test", "-p", package, "--locked", "--no-fail-fast"],
        );
        step.lines = vec![owned(&[
            "env",
            "-u",
            "CARGO_BUILD_TARGET",
            "cargo",
            "test",
            "-p",
            package,
            "--locked",
            "--no-fail-fast",
        ])];
        let expected_csv = scoped_cargo_features(context, &two_d).join(",");
        let expected_cmd = owned(&[
            "cargo",
            "test",
            "-p",
            package,
            "--no-default-features",
            "--features",
            &expected_csv,
            "--locked",
            "--no-fail-fast",
        ]);
        match rewrite_step(&step, &inventory, &two_d) {
            RewriteOutcome::Rewritten { command, lines } => {
                assert_eq!(command, expected_cmd, "{step_id}");
                assert_eq!(
                    lines,
                    vec![[owned(&["env", "-u", "CARGO_BUILD_TARGET"]), expected_cmd].concat()],
                    "{step_id}"
                );
            }
            other => panic!("{step_id}: expected Rewritten, got {other:?}"),
        }
        assert_eq!(
            rewrite_step(&step, &inventory, &full),
            RewriteOutcome::Unchanged,
            "{step_id} must stay unchanged under full"
        );
    }

    let nativeaot = catalog_step(
        "breadth.acacia-build.nativeaot",
        Some("libtest"),
        &[
            "cargo",
            "test",
            "-p",
            "acacia-build",
            "--features",
            "scripting",
            "--lib",
            "build::tests::desktop_nativeaot_payload_is_a_single_native_library_without_runtimeconfig",
            "--locked",
            "--no-fail-fast",
            "--",
            "--ignored",
            "--exact",
        ],
    );
    let expected_2d_csv = scoped_cargo_features(CargoFeatureContext::Build, &two_d).join(",");
    assert_eq!(
        rewrite_step(&nativeaot, &inventory, &two_d),
        RewriteOutcome::Rewritten {
            command: owned(&[
                "cargo",
                "test",
                "-p",
                "acacia-build",
                "--no-default-features",
                "--features",
                &expected_2d_csv,
                "--lib",
                "build::tests::desktop_nativeaot_payload_is_a_single_native_library_without_runtimeconfig",
                "--locked",
                "--no-fail-fast",
                "--",
                "--ignored",
                "--exact",
            ]),
            lines: vec![owned(&[
                "cargo",
                "test",
                "-p",
                "acacia-build",
                "--no-default-features",
                "--features",
                &expected_2d_csv,
                "--lib",
                "build::tests::desktop_nativeaot_payload_is_a_single_native_library_without_runtimeconfig",
                "--locked",
                "--no-fail-fast",
                "--",
                "--ignored",
                "--exact",
            ])],
        }
    );
    let no_scripting = bundled("core");
    assert_eq!(
        rewrite_step(&nativeaot, &inventory, &no_scripting),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );
    assert_eq!(rewrite_step(&nativeaot, &inventory, &full), RewriteOutcome::Unchanged);
}

#[test]
fn rewrite_step_scopes_import_cli_and_test_runner() {
    let inventory = workspace_inventory();
    let two_d = bundled("2d");
    let three_d = bundled("3d");
    let full = bundled("full");

    let import_cli_default = catalog_step(
        "custom.import-cli-default",
        Some("libtest"),
        &["cargo", "test", "-p", "acacia-import-cli", "--lib", "--locked"],
    );
    let expected_import_cli_csv = scoped_cargo_features(CargoFeatureContext::ImportCli, &two_d).join(",");
    assert_eq!(
        rewrite_step(&import_cli_default, &inventory, &two_d),
        RewriteOutcome::Rewritten {
            command: owned(&[
                "cargo",
                "test",
                "-p",
                "acacia-import-cli",
                "--no-default-features",
                "--features",
                &expected_import_cli_csv,
                "--lib",
                "--locked",
            ]),
            lines: vec![owned(&[
                "cargo",
                "test",
                "-p",
                "acacia-import-cli",
                "--no-default-features",
                "--features",
                &expected_import_cli_csv,
                "--lib",
                "--locked",
            ])],
        }
    );
    assert_eq!(
        rewrite_step(&import_cli_default, &inventory, &full),
        RewriteOutcome::Unchanged
    );

    let import_cli_worker = catalog_step(
        "fast.import-cli-worker-imports",
        Some("libtest"),
        &[
            "cargo",
            "test",
            "-p",
            "acacia-import-cli",
            "--features",
            "import-worker-fixtures",
            "--test",
            "integration",
            "--locked",
        ],
    );
    assert_eq!(
        rewrite_step(&import_cli_worker, &inventory, &two_d),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );
    assert_eq!(
        rewrite_step(&import_cli_worker, &inventory, &three_d),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );
    let model_imports = resolve_editor_engine_packages([
        "acacia-import-fbx",
        "acacia-import-gltf",
        "acacia-import-obj",
        "acacia-ui",
    ])
    .unwrap();
    assert!(matches!(
        rewrite_step(&import_cli_worker, &inventory, &model_imports),
        RewriteOutcome::Rewritten { .. }
    ));
    assert_eq!(
        rewrite_step(&import_cli_worker, &inventory, &full),
        RewriteOutcome::Unchanged
    );

    let test_runner_default = catalog_step(
        "custom.test-runner-default",
        Some("libtest"),
        &["cargo", "test", "-p", "acacia-test-runner", "--lib", "--locked"],
    );
    let expected_runner_csv = scoped_cargo_features(CargoFeatureContext::TestRunner, &two_d).join(",");
    assert_eq!(
        rewrite_step(&test_runner_default, &inventory, &two_d),
        RewriteOutcome::Rewritten {
            command: owned(&[
                "cargo",
                "test",
                "-p",
                "acacia-test-runner",
                "--no-default-features",
                "--features",
                &expected_runner_csv,
                "--lib",
                "--locked",
            ]),
            lines: vec![owned(&[
                "cargo",
                "test",
                "-p",
                "acacia-test-runner",
                "--no-default-features",
                "--features",
                &expected_runner_csv,
                "--lib",
                "--locked",
            ])],
        }
    );
    assert_eq!(
        rewrite_step(&test_runner_default, &inventory, &full),
        RewriteOutcome::Unchanged
    );

    let web_capture = catalog_step(
        "web.project-tests-managed-capture",
        Some("libtest"),
        &[
            "cargo",
            "test",
            "--locked",
            "-p",
            "acacia-test-runner",
            "--no-default-features",
            "--features",
            "build,scripting,acacia-input,acacia-rendering3d,acacia-window",
            "--test",
            "integration",
        ],
    );
    assert_eq!(
        rewrite_step(&web_capture, &inventory, &two_d),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );
    assert_eq!(
        rewrite_step(&web_capture, &inventory, &three_d),
        RewriteOutcome::Unchanged
    );

    let audio_managed = catalog_step(
        "coreclr.project-tests-audio-managed",
        Some("libtest"),
        &[
            "cargo",
            "test",
            "--locked",
            "-p",
            "acacia-test-runner",
            "--no-default-features",
            "--features",
            "build,scripting,scripting-rs,acacia-audio,acacia-rendering2d,acacia-rendering3d",
            "--test",
            "integration",
        ],
    );
    assert_eq!(
        rewrite_step(&audio_managed, &inventory, &two_d),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );
    assert_eq!(
        rewrite_step(&audio_managed, &inventory, &three_d),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );
    let audio_profile = resolve_editor_engine_packages([
        "acacia-script-cs",
        "acacia-script-rs",
        "acacia-audio",
        "acacia-rendering2d",
        "acacia-rendering3d",
    ])
    .unwrap();
    assert_eq!(
        rewrite_step(&audio_managed, &inventory, &audio_profile),
        RewriteOutcome::Unchanged
    );
}
