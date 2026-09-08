/// The steps every platform tier extends. A step pinned to a single host cannot
/// live here: neither `Mac` nor `Linux` tolerates an `Unavailable` step, so a
/// host-pinned member makes the other platform's tier structurally red. Such a
/// step is extended by the tiers that can actually reach it, as `dogfood_steps`
/// is below.
/// A step naming a GPU adapter class cannot live here either, because the class
/// a tier can satisfy is a property of the tier's host, not of the shared
/// baseline.
/// Target-device acceptance scopes are platform-mapped by the tiers below. The
/// complete-catalog step needs the full evidence set, so it lives only in the
/// acceptance and all tiers.
pub(crate) fn headless_validation_steps() -> Vec<Step> {
    let mut steps = fast_steps();
    steps.extend(editor_steps());
    steps.extend(replay_steps());
    steps.extend(ui_doc_steps());
    steps.extend(input_steps());
    steps.extend(viewport_steps());
    steps.extend(tilemap_steps());
    steps.extend(physics_steps());
    steps.extend(headless_acceptance_steps());
    steps.extend(coreclr_steps());
    steps.extend(dogfood_runtime_steps());
    steps.extend(feature_isolation_steps());
    dedup_steps(steps)
}

pub(crate) fn all_steps() -> Vec<Step> {
    let mut steps = headless_validation_steps();
    steps.extend(acceptance_steps());
    steps.extend(gpu_steps());
    steps.extend(dogfood_steps());
    steps.extend(net_impairment_steps());
    steps.extend(quality_steps());
    steps.extend(soundness_steps());
    steps.extend(ui_linux_steps());
    steps.extend(ui_mac_steps());
    steps.extend(breadth_steps());
    steps.extend(feature_coverage_steps());
    steps.extend(release_steps());
    dedup_steps(steps)
}

pub(crate) fn mac_steps() -> Vec<Step> {
    let mut steps = headless_validation_steps();
    steps.extend(target_device_acceptance_steps(&[
        AcceptancePartition::Ios,
        AcceptancePartition::Android,
    ]));
    steps.extend(gpu_steps());
    steps.extend(quality_steps());
    steps.extend(ui_mac_steps());
    steps.extend(breadth_steps());
    dedup_steps(steps)
}

pub(crate) fn linux_steps() -> Vec<Step> {
    let mut steps = headless_validation_steps();
    steps.extend(target_device_acceptance_steps(&[
        AcceptancePartition::Android,
    ]));
    steps.extend(gpu_software_steps());
    steps.extend(dogfood_steps());
    steps.extend(net_impairment_steps());
    steps.extend(quality_steps());
    steps.extend(ui_linux_steps());
    dedup_steps(steps)
}

pub(crate) fn windows_steps() -> Vec<Step> {
    target_device_acceptance_steps(&[AcceptancePartition::Windows])
}

pub(crate) fn fast_steps() -> Vec<Step> {
    vec![
        Step::command("fast.rustfmt", "rustfmt check", "cargo", vec!["fmt", "--check"])
            .no_cache()
            .with_timeout(Duration::from_secs(120)),
        Step::command(
            "fast.line-cap",
            "source line cap check",
            "cargo",
            vec!["run", "-p", "acacia-dev", "--", "line-cap"],
        )
        .no_cache()
        .requiring_host(HostPlatform::UnixDesktop)
        // Queues on cargo's artifact-directory lock behind concurrent steps;
        // the check itself is seconds.
        .with_timeout(Duration::from_secs(900)),
        Step::command(
            "fast.unsafe-budget",
            "unsafe keyword budget check",
            "cargo",
            vec!["run", "-p", "acacia-dev", "--", "unsafe-budget"],
        )
        .no_cache()
        .requiring_host(HostPlatform::UnixDesktop)
        // Queues on cargo's artifact-directory lock behind concurrent steps;
        // the check itself is seconds.
        .with_timeout(Duration::from_secs(900)),
        Step::command(
            "fast.complexity",
            "source cyclomatic complexity check",
            "cargo",
            vec!["run", "-p", "acacia-dev", "--", "complexity"],
        )
        .no_cache()
        .requiring_host(HostPlatform::UnixDesktop)
        // Queues on cargo's artifact-directory lock behind concurrent steps;
        // the check itself is seconds.
        .with_timeout(Duration::from_secs(900)),
        Step::command(
            "fast.game-cli-clippy",
            "game CLI baseline clippy",
            "cargo",
            vec![
                "clippy",
                "--no-deps",
                "-p",
                "acacia-cli",
                "--all-targets",
            ],
        )
        .no_cache()
        // Clippy builds under the shared artifact-directory lock alongside
        // concurrent steps; the budget covers compile plus queue.
        .with_timeout(Duration::from_secs(1_200)),
        Step::command(
            "fast.dev-cli-clippy",
            "dev tooling baseline clippy",
            "cargo",
            vec![
                "clippy",
                "--no-deps",
                "-p",
                "acacia-dev",
                "--all-targets",
            ],
        )
        .no_cache()
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(1_200)),
        Step::command(
            "fast.editor-clippy",
            "editor baseline clippy",
            "cargo",
            vec![
                "clippy",
                "--no-deps",
                "-p",
                "acacia-editor",
                "-p",
                "acacia-editor-runtime",
                "-p",
                "acacia-editor-mcp",
                "--all-targets",
            ],
        )
        .no_cache()
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(1_200)),
        dev_test_step(),
        ecs_package_test_step(),
        script_rs_package_test_step(false),
        script_rs_package_test_step(true),
        script_rs_doc_test_step(),
        import_fixture_worker_step(),
        import_format_contract_step(),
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
            LibtestSelection::new(
                Some(
                    "sprite_atlas_importer::tests::unsupported_atlas_options_are_rejected_instead_of_ignored",
                ),
                true,
                false,
            ),
            vec![LibtestSuite::new(
                "acacia-import",
                CargoTestTarget::Lib)],
        )
        // Queues on cargo's artifact-directory lock behind concurrent steps.
        .with_timeout(Duration::from_secs(900)),
        editor_package_test_step(),
        play_child_fixture_step(),
        editor_play_package_test_step(),
        editor_runtime_package_test_step(),
        play_child_package_test_step(),
        linked_project_play_step(),
        editor_host_package_test_step(),
        libtest_step(
            "fast.managed-engine-sniff",
            "editor managed engine assembly sniff",
            vec![
                "test",
                "-p",
                "acacia-engine-packages",
                "--lib",
                "managed::tests::",
            ],
            LibtestSelection::new(Some("managed::tests::"), false, false),
            vec![LibtestSuite::new(
                "acacia-engine-packages",
                CargoTestTarget::Lib)],
        )
        // Concurrent steps share one target directory and serialize on
        // cargo's artifact-directory lock; the budget covers the wait, the
        // test itself runs in seconds.
        .with_timeout(Duration::from_secs(900)),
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
            LibtestSelection::new(
                Some("pending_script_diagnostics::tests::"),
                false,
                false,
            ),
            vec![LibtestSuite::new(
                "acacia-runtime",
                CargoTestTarget::Lib)],
        )
        // Queues on cargo's artifact-directory lock behind concurrent steps.
        .with_timeout(Duration::from_secs(900)),
        // The plugin-dylib script tests are gated on three non-default
        // features at once, so no other step in this tier compiles them. They
        // are the only coverage of the host/plugin ABI layout guard, which is
        // exactly the check that goes quiet when a feature silently changes a
        // struct's layout on one side of the boundary.
        libtest_step(
            "fast.runtime-plugin-dylib-scripts",
            "runtime plugin dylib script contracts",
            vec![
                "test",
                "-p",
                "acacia-runtime",
                "--no-default-features",
                "--features",
                "scripting-rs,native-plugin-dylib,acacia-physics3d",
                "--lib",
                "rust_scripts::tests::",
                "--",
                // Each test loads a plugin dylib into this process and
                // registers its components; two at once collide in the
                // archetype table and abort the harness.
                "--test-threads=1",
            ],
            LibtestSelection::new(Some("rust_scripts::tests::"), false, false),
            vec![LibtestSuite::new(
                "acacia-runtime",
                CargoTestTarget::Lib)],
        )
        // Builds each fixture plugin as its own cargo workspace, then queues
        // on cargo's artifact-directory lock behind concurrent steps.
        .with_timeout(Duration::from_secs(900)),
        libtest_step(
            "fast.editor-shell-tests",
            "editor shell unit tests",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--bin",
                "acacia-editor-shell",
                "--features",
                "import-worker-fixtures",
                "--",
                "--test-threads=1",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-editor-shell",
                CargoTestTarget::Bin("acacia-editor-shell"))

            .unix_only(),
            ],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)
        .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
        .with_workspace_env("ACACIA_PLAY_CHILD_PATH", PLAY_CHILD_FIXTURE)
        .requiring_workspace_executable(PLAY_CHILD_FIXTURE)
        .with_env("RUST_TEST_THREADS", "1")
        // Viewport tests build their graphics from the adapter env, so the
        // step names the class the fleet provides; these tests measure real
        // hardware on every host rather than llvmpipe on some of them.
        .with_env("ACACIA_GPU_TEST_ADAPTER", host_gpu_adapter_class())
        // Serial tests plus queueing on cargo's artifact-directory lock while
        // concurrent steps hold it; the largest budget in the tier because
        // both costs land on this one step.
        .with_timeout(Duration::from_secs(1_800)),
        editor_cli_test_step(),
        libtest_step(
            "fast.editor-mcp-tests",
            "MCP protocol tests",
            vec!["test", "-p", "acacia-editor-mcp"],
            LibtestSelection::new(None, false, false).with_package_wide(true),
            vec![LibtestSuite::new(
                "acacia-editor-mcp",
                CargoTestTarget::Bin("acacia-editor-mcp"))
            ],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)
        .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
        // Covers queueing on cargo's artifact-directory lock while
        // concurrent steps hold it; the protocol tests finish in seconds.
        .with_timeout(Duration::from_secs(900)),
        managed_native_ffi_step(),
        dotnet_engine_test_step(),
        dotnet_browser_network_test_step(),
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
        .with_artifact_evidence()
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
                "-p:AcaciaEnginePackageDefines=ACACIA_ENGINE_PACKAGE_ACACIA_CORE%3BACACIA_ENGINE_PACKAGE_ACACIA_RENDERING",
            ],
        )
        .with_artifact_evidence()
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
                "-p:AcaciaEnginePackageDefines=ACACIA_ENGINE_PACKAGE_ACACIA_CORE%3BACACIA_ENGINE_PACKAGE_ACACIA_INPUT%3BACACIA_ENGINE_PACKAGE_ACACIA_RENDERING%3BACACIA_ENGINE_PACKAGE_ACACIA_WINDOW",
            ],
        )
        .with_artifact_evidence()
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
        .with_artifact_evidence()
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
        dotnet_editor_test_step(),
        Step::command(
            "fast.dotnet-tool-restore",
            "pinned dotnet tool restore",
            "dotnet",
            vec!["tool", "restore"],
        )
        .no_cache()
        .with_timeout(Duration::from_secs(300)),
        dotnet_weaver_test_step().after("fast.dotnet-tool-restore"),
        Step::command(
            "fast.bindgen-consistency",
            "generated FFI binding consistency",
            "cargo",
            vec!["run", "-p", "acacia-dev", "--", "check-bindgen"],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        // Run-shaped steps build the unpinned dev binary and queue on cargo's
        // artifact-directory lock behind whichever concurrent steps hold it,
        // so the budget covers the queue, not the check.
        .with_timeout(Duration::from_secs(1_200)),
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
        .requiring_host(HostPlatform::UnixDesktop)
        // Same artifact-lock queueing as the bindgen step above.
        .with_timeout(Duration::from_secs(1_200)),
    ]
}

pub(crate) fn tilemap_steps() -> Vec<Step> {
    vec![
        libtest_step(
            "tilemap.visible-range",
            "tilemap visible range tests",
            vec!["test", "-p", "acacia-tilemap", "--lib", "visible_range"],
            LibtestSelection::new(Some("visible_range"), false, false),
            tilemap_filtered_lib_suite(),
        )
        .with_timeout(Duration::from_secs(180)),
        libtest_step(
            "tilemap.frame-prep",
            "tilemap frame prep tests",
            vec!["test", "-p", "acacia-tilemap", "--lib", "frame_prep"],
            LibtestSelection::new(Some("frame_prep"), false, false),
            tilemap_filtered_lib_suite(),
        )
        .with_timeout(Duration::from_secs(180)),
        libtest_step(
            "tilemap.isometric-picking",
            "tilemap isometric picking tests",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--lib",
                "isometric_cell_from_local_picks_the_containing_diamond",
            ],
            LibtestSelection::new(
                Some("isometric_cell_from_local_picks_the_containing_diamond"),
                false,
                false,
            ),
            tilemap_filtered_lib_suite(),
        )
        .with_timeout(Duration::from_secs(180)),
        libtest_step(
            "tilemap.viewport-end-to-end",
            "tilemap end-to-end viewport tests",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--test",
                "end_to_end",
                "--features",
                "render",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-tilemap",
                CargoTestTarget::IntegrationTest("end_to_end"),
            )],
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
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-tilemap",
                CargoTestTarget::IntegrationTest("collision_integration"),
            )],
        )
        .with_timeout(Duration::from_secs(240)),
        libtest_step(
            "tilemap.collision-invalidation",
            "tilemap collision invalidation tests",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--test",
                "collision_invalidation",
                "--features",
                "physics-2d",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-tilemap",
                CargoTestTarget::IntegrationTest("collision_invalidation"),
            )],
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
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-tilemap",
                CargoTestTarget::IntegrationTest("shader_parse"),
            )],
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
            LibtestSelection::new(None, false, false).with_package_wide(true),
            library_and_docs_suites("acacia-physics3d", "acacia_physics3d"),
        )
        .with_timeout(Duration::from_secs(240)),
        libtest_step(
            "physics.3d-ffi",
            "physics 3D FFI domain tests",
            vec![
                "test",
                "-p",
                "acacia-physics3d",
                "--no-default-features",
                "--features",
                "ffi",
                "--test",
                "ffi",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-physics3d",
                CargoTestTarget::IntegrationTest("ffi"),
            )],
        )
        .with_timeout(Duration::from_secs(240)),
        libtest_step(
            "physics.2d-api",
            "physics 2D API tests",
            vec!["test", "-p", "acacia-physics2d"],
            LibtestSelection::new(None, false, false).with_package_wide(true),
            library_and_docs_suites("acacia-physics2d", "acacia_physics2d"),
        )
        .with_timeout(Duration::from_secs(240)),
        libtest_step(
            "physics.2d-ffi",
            "physics 2D FFI domain tests",
            vec![
                "test",
                "-p",
                "acacia-physics2d",
                "--no-default-features",
                "--features",
                "ffi",
                "--test",
                "ffi",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-physics2d",
                CargoTestTarget::IntegrationTest("ffi"),
            )],
        )
        .with_timeout(Duration::from_secs(240)),
        physics_3d_rapier_test_step(),
        physics_2d_rapier_test_step(),
    ]
}
