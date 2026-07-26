pub(crate) fn headless_validation_steps() -> Vec<Step> {
    let mut steps = fast_steps();
    steps.extend(editor_steps());
    steps.extend(replay_steps());
    steps.extend(ui_doc_steps());
    steps.extend(input_steps());
    steps.extend(viewport_steps());
    steps.extend(tilemap_steps());
    steps.extend(physics_steps());
    steps.extend(acceptance_steps());
    steps.extend(coreclr_steps());
    steps.extend(gpu_steps());
    steps.extend(dogfood_steps());
    steps.extend(dogfood_runtime_steps());
    steps.extend(feature_isolation_steps());
    dedup_steps(steps)
}

pub(crate) fn all_steps() -> Vec<Step> {
    let mut steps = headless_validation_steps();
    steps.extend(quality_steps());
    steps.extend(ui_linux_steps());
    steps.extend(ui_mac_steps());
    steps.extend(release_steps());
    steps.extend(build_matrix_steps());
    steps.extend(device_smoke_steps());
    dedup_steps(steps)
}

pub(crate) fn mac_steps() -> Vec<Step> {
    let mut steps = headless_validation_steps();
    steps.extend(quality_steps());
    steps.extend(ui_mac_steps());
    dedup_steps(steps)
}

pub(crate) fn linux_steps() -> Vec<Step> {
    let mut steps = headless_validation_steps();
    steps.extend(quality_steps());
    steps.extend(ui_linux_steps());
    dedup_steps(steps)
}

pub(crate) fn android_steps() -> Vec<Step> {
    headless_validation_steps()
}

pub(crate) fn fast_steps() -> Vec<Step> {
    vec![
        Step::command("fast.rustfmt", "rustfmt check", "cargo", vec!["fmt", "--check"])
            .with_timeout(Duration::from_secs(120)),
        Step::command(
            "fast.line-cap",
            "source line cap check",
            "cargo",
            vec!["run", "-p", "acacia-dev", "--", "line-cap"],
        )
        .with_timeout(Duration::from_secs(120)),
        Step::command(
            "fast.editor-clippy",
            "editor baseline clippy",
            "cargo",
            vec![
                "clippy",
                "--no-deps",
                "-p",
                "acacia-dev",
                "-p",
                "acacia-cli",
                "-p",
                "acacia-editor",
                "-p",
                "acacia-editor-runtime",
                "-p",
                "acacia-editor-mcp",
                "--all-targets",
            ],
        )
        .with_timeout(Duration::from_secs(600)),
        libtest_step(
            "fast.dev-tests",
            "dev runner unit tests",
            vec!["test", "-p", "acacia-dev"],
            None,
            vec![],
            1,
        )
        .with_timeout(Duration::from_secs(90)),
        import_fixture_worker_step(),
        libtest_step(
            "fast.import-format-contracts",
            "default-feature import format contracts",
            vec![
                "test",
                "-p",
                "acacia-import-cli",
                "--no-default-features",
            ],
            None,
            vec![
                "import_model::tests::stage_external_model_rejects_unsupported_extension",
                "rejects_unsupported_extension",
            ],
            2,
        )
        .with_timeout(Duration::from_secs(180)),
        libtest_step(
            "fast.sprite-atlas-option-rejection",
            "sprite atlas option rejection contract",
            vec![
                "test",
                "-p",
                "acacia-import",
                "--lib",
                "sprite_atlas_importer::tests::unsupported_atlas_options_are_rejected_instead_of_ignored",
                "--",
                "--exact",
            ],
            Some(
                "sprite_atlas_importer::tests::unsupported_atlas_options_are_rejected_instead_of_ignored",
            ),
            vec![
                "sprite_atlas_importer::tests::unsupported_atlas_options_are_rejected_instead_of_ignored",
            ],
            1,
        )
        .with_timeout(Duration::from_secs(180)),
        fixture_backed_editor_test(
            "fast.editor-tests",
            "editor crate unit and integration tests",
            vec![
                "test",
                "-p",
                "acacia-editor",
                "--features",
                "import-worker-fixtures",
            ],
            None,
            vec![],
            1,
            Duration::from_secs(240),
        ),
        libtest_step(
            "fast.editor-runtime-tests",
            "editor runtime ordinary tests",
            vec!["test", "-p", "acacia-editor-runtime"],
            None,
            vec![],
            1,
        )
        .with_timeout(Duration::from_secs(240)),
        libtest_step(
            "fast.runtime-pending-script-diagnostics",
            "runtime pending-script diagnostic contract",
            vec![
                "test",
                "-p",
                "acacia-runtime",
                "--no-default-features",
                "--features",
                "scripting-rs",
                "--lib",
                "pending_script_diagnostics::tests::",
            ],
            Some("pending_script_diagnostics::tests::"),
            vec![
                "pending_script_diagnostics::tests::stable_unroutable_pending_script_reports_exactly_one_error_over_three_frames",
                "pending_script_diagnostics::tests::unrelated_error_does_not_match_the_pending_script_diagnostic_contract",
                "pending_script_diagnostics::tests::unroutable_pending_script_fields_survive_for_retry",
                "pending_script_diagnostics::tests::unroutable_pending_script_does_not_stop_later_systems",
                "pending_script_diagnostics::tests::changed_or_cleared_diagnostic_reports_again",
            ],
            5,
        )
        .with_timeout(Duration::from_secs(240)),
        libtest_step(
            "fast.editor-shell-tests",
            "editor shell unit tests",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--bin",
                "acacia-editor-shell",
                "--",
                "--test-threads=1",
            ],
            None,
            vec![],
            1,
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(600)),
        editor_cli_test_step(),
        libtest_step(
            "fast.editor-mcp-tests",
            "MCP protocol tests",
            vec!["test", "-p", "acacia-editor-mcp"],
            None,
            vec![],
            1,
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "fast.dotnet-engine-tests",
            "C# Engine tests",
            "dotnet",
            vec![
                "test",
                "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj",
                "--nologo",
            ],
        )
        .with_evidence(EvidencePolicy::custom_harness(
            "Passed!", "Passed:", 1,
        ))
        .with_env("ACACIA_REQUIRE_NATIVE_FFI", "1")
        .no_cache()
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "fast.dotnet-browser-network-tests",
            "C# Engine browser network contract tests",
            "dotnet",
            vec![
                "test",
                "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj",
                "--nologo",
                "--artifacts-path",
                "target/acacia-dev/managed-browser-network-contract",
                "--filter",
                "FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_",
                "-p:AcaciaBrowser=true",
                "-p:AcaciaSkipNativeBuild=true",
                "-p:SkipCargoBuildForTests=true",
            ],
        )
        .with_evidence(EvidencePolicy::custom_harness(
            "Passed!", "Passed:", 1,
        ))
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "fast.dotnet-input-package-build",
            "C# Engine input-only package build",
            "dotnet",
            vec![
                "build",
                "dotnet/Acacia/Engine/Acacia.Engine.csproj",
                "--nologo",
                "--artifacts-path",
                "target/acacia-dev/managed-package-window-absent",
                "-p:AcaciaEnginePackageDefines=ACACIA_ENGINE_PACKAGE_ACACIA_CORE%3BACACIA_ENGINE_PACKAGE_ACACIA_INPUT",
            ],
        )
        .with_evidence(EvidencePolicy::ArtifactInspection)
        .producing_workspace_artifact(
            "target/acacia-dev/managed-package-window-absent/bin/Acacia.Engine/debug/Acacia.Engine.dll",
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "fast.dotnet-render-package-build",
            "C# Engine render-only package build",
            "dotnet",
            vec![
                "build",
                "dotnet/Acacia/Engine/Acacia.Engine.csproj",
                "--nologo",
                "--artifacts-path",
                "target/acacia-dev/managed-package-render-only",
                "-p:AcaciaEnginePackageDefines=ACACIA_ENGINE_PACKAGE_ACACIA_CORE%3BACACIA_ENGINE_PACKAGE_ACACIA_RENDER",
            ],
        )
        .with_evidence(EvidencePolicy::ArtifactInspection)
        .producing_workspace_artifact(
            "target/acacia-dev/managed-package-render-only/bin/Acacia.Engine/debug/Acacia.Engine.dll",
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "fast.dotnet-window-package-build",
            "C# Engine window package build",
            "dotnet",
            vec![
                "build",
                "dotnet/Acacia/Engine/Acacia.Engine.csproj",
                "--nologo",
                "--artifacts-path",
                "target/acacia-dev/managed-package-window-present",
                "-p:AcaciaEnginePackageDefines=ACACIA_ENGINE_PACKAGE_ACACIA_CORE%3BACACIA_ENGINE_PACKAGE_ACACIA_INPUT%3BACACIA_ENGINE_PACKAGE_ACACIA_RENDER%3BACACIA_ENGINE_PACKAGE_ACACIA_WINDOW",
            ],
        )
        .with_evidence(EvidencePolicy::ArtifactInspection)
        .producing_workspace_artifact(
            "target/acacia-dev/managed-package-window-present/bin/Acacia.Engine/debug/Acacia.Engine.dll",
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "fast.dotnet-package-surface",
            "C# Engine package surface verification",
            "dotnet",
            vec![
                "run",
                "--project",
                "dotnet/Acacia/Engine/PackageSurfaceVerifier/PackageSurfaceVerifier.csproj",
                "--",
                "target/acacia-dev/managed-package-window-absent/bin/Acacia.Engine/debug/Acacia.Engine.dll",
                "target/acacia-dev/managed-package-render-only/bin/Acacia.Engine/debug/Acacia.Engine.dll",
                "target/acacia-dev/managed-package-window-present/bin/Acacia.Engine/debug/Acacia.Engine.dll",
            ],
        )
        .with_evidence(EvidencePolicy::ArtifactInspection)
        .requiring_workspace_artifact(
            "target/acacia-dev/managed-package-window-absent/bin/Acacia.Engine/debug/Acacia.Engine.dll",
        )
        .requiring_workspace_artifact(
            "target/acacia-dev/managed-package-render-only/bin/Acacia.Engine/debug/Acacia.Engine.dll",
        )
        .requiring_workspace_artifact(
            "target/acacia-dev/managed-package-window-present/bin/Acacia.Engine/debug/Acacia.Engine.dll",
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "fast.dotnet-editor-tests",
            "C# Editor tests",
            "dotnet",
            vec![
                "test",
                "dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj",
                "--nologo",
            ],
        )
        .with_evidence(EvidencePolicy::custom_harness(
            "Passed!", "Passed:", 1,
        ))
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "fast.dotnet-tool-restore",
            "pinned dotnet tool restore",
            "dotnet",
            vec!["tool", "restore"],
        )
        .no_cache()
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "fast.dotnet-weaver-tests",
            "C# Weaver tests",
            "dotnet",
            vec![
                "test",
                "dotnet/Acacia/Weaver/Tests/WeaverTests.csproj",
                "--nologo",
            ],
        )
        .with_evidence(EvidencePolicy::custom_harness(
            "Passed!", "Passed:", 1,
        ))
        .with_env("ACACIA_REQUIRE_ILVERIFY", "1")
        .no_cache()
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "fast.bindgen-consistency",
            "generated FFI binding consistency",
            "cargo",
            vec!["run", "-p", "acacia-dev", "--", "check-bindgen"],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "fast.engine-package-sync",
            "engine package catalog consistency",
            "cargo",
            vec![
                "run",
                "-p",
                "acacia-dev",
                "--",
                "engine-package-sync",
                "--check",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
    ]
}

pub(crate) fn tilemap_steps() -> Vec<Step> {
    vec![
        libtest_step(
            "tilemap.visible-range",
            "tilemap visible range tests",
            vec!["test", "-p", "acacia-tilemap", "visible_range"],
            Some("visible_range"),
            vec![],
            1,
        )
        .with_timeout(Duration::from_secs(180)),
        libtest_step(
            "tilemap.frame-prep",
            "tilemap frame prep tests",
            vec!["test", "-p", "acacia-tilemap", "frame_prep"],
            Some("frame_prep"),
            vec![],
            1,
        )
        .with_timeout(Duration::from_secs(180)),
        libtest_step(
            "tilemap.isometric-picking",
            "tilemap isometric picking tests",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "isometric_cell_from_local_picks_the_containing_diamond",
            ],
            Some("isometric_cell_from_local_picks_the_containing_diamond"),
            vec![],
            1,
        )
        .with_timeout(Duration::from_secs(180)),
        libtest_step(
            "tilemap.viewport-end-to-end",
            "tilemap end-to-end viewport tests",
            vec!["test", "-p", "acacia-tilemap", "--test", "end_to_end"],
            None,
            vec![],
            1,
        )
        .with_timeout(Duration::from_secs(240)),
        libtest_step(
            "tilemap.collision-integration",
            "tilemap collision integration tests",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--test",
                "collision_integration",
                "--features",
                "physics-2d",
            ],
            None,
            vec![],
            1,
        )
        .with_timeout(Duration::from_secs(240)),
        libtest_step(
            "tilemap.shader-parse",
            "tilemap shader parse tests",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--test",
                "shader_parse",
                "--features",
                "shader-authoring",
            ],
            None,
            vec![],
            1,
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

pub(crate) fn physics_steps() -> Vec<Step> {
    vec![
        libtest_step(
            "physics.3d-api",
            "physics 3D API tests",
            vec!["test", "-p", "acacia-physics3d"],
            None,
            vec![],
            1,
        )
        .with_timeout(Duration::from_secs(240)),
        libtest_step(
            "physics.2d-api",
            "physics 2D API tests",
            vec!["test", "-p", "acacia-physics2d"],
            None,
            vec![],
            1,
        )
        .with_timeout(Duration::from_secs(240)),
        libtest_step(
            "physics.3d-rapier",
            "physics 3D rapier backend phase-gate tests",
            vec!["test", "-p", "acacia-physics3d-rapier"],
            None,
            vec![],
            1,
        )
        .with_timeout(Duration::from_secs(300)),
        libtest_step(
            "physics.2d-rapier",
            "physics 2D rapier backend phase-gate tests",
            vec!["test", "-p", "acacia-physics2d-rapier"],
            None,
            vec![],
            1,
        )
        .with_timeout(Duration::from_secs(300)),
    ]
}

pub(crate) fn acceptance_steps() -> Vec<Step> {
    vec![
        libtest_step(
            "acceptance.feature-contract",
            "acceptance feature contract tests",
            vec![
                "test",
                "-p",
                "acacia-acceptance",
                "--test",
                "feature_contract",
            ],
            None,
            vec![
                "checked_in_features_have_qualified_metadata_and_exact_step_matches",
                "deterministic_dev_filter_selects_the_exact_checked_in_scenarios",
            ],
            2,
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "acceptance.deterministic-scenarios",
            "acceptance scenarios",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-acceptance",
                "--test",
                "acceptance",
                "--",
                "--tags",
                "@deterministic and not @gpu and not @wallclock",
            ],
        )
        .with_evidence(EvidencePolicy::custom_harness(
            "ACACIA_ACCEPTANCE_FINAL_V1 selected=4 passed=4 failed=0 skipped=0",
            "selected=",
            4,
        ))
        .with_workspace_env(
            "ACACIA_ACCEPTANCE_FEATURES",
            "crates/acacia-acceptance/tests/features",
        )
        .with_workspace_env(
            "ACACIA_ACCEPTANCE_EVIDENCE",
            "target/acacia-dev/evidence/acceptance.tsv",
        )
        .producing_workspace_artifact("target/acacia-dev/evidence/acceptance.tsv")
        .with_timeout(Duration::from_secs(600)),
    ]
}

pub(crate) fn coreclr_steps() -> Vec<Step> {
    let mut steps = coreclr_no_run_steps();
    steps.extend([
        isolated_coreclr_step(
            "coreclr.scripted-play",
            "CoreCLR scripted play",
            "scripted_play",
            "coreclr_script_executes_and_mutates_transform",
        ),
        isolated_coreclr_step(
            "coreclr.input-injection",
            "CoreCLR input injection",
            "input_injection",
            "injected_keys_reach_a_script_via_the_keyboard_api",
        ),
    ]);
    steps
}

pub(crate) fn coreclr_no_run_steps() -> Vec<Step> {
    vec![
        coreclr_no_run_step(
            "coreclr.scripted-play-compile",
            "CoreCLR scripted play compile",
            "scripted_play",
        ),
        coreclr_no_run_step(
            "coreclr.input-injection-compile",
            "CoreCLR input injection compile",
            "input_injection",
        ),
    ]
}

pub(crate) fn coreclr_no_run_step(
    id: &'static str,
    name: &'static str,
    test_file: &'static str,
) -> Step {
    Step::command(
        id,
        name,
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor-runtime",
            "--test",
            test_file,
            "--no-run",
        ],
    )
    .with_evidence(EvidencePolicy::CompileOnly)
    .with_timeout(Duration::from_secs(180))
}

pub(crate) fn isolated_coreclr_step(
    id: &'static str,
    name: &'static str,
    test_file: &'static str,
    test_name: &'static str,
) -> Step {
    libtest_step(
        id,
        name,
        vec![
            "test",
            "-p",
            "acacia-editor-runtime",
            "--test",
            test_file,
            test_name,
            "--",
            "--ignored",
            "--exact",
            "--test-threads=1",
        ],
        Some(test_name),
        vec![test_name],
        1,
    )
    .with_env("RUST_TEST_THREADS", "1")
    .with_env("ACACIA_VERIFY_STRICT_CORECLR", "1")
    .with_timeout(Duration::from_secs(300))
}
