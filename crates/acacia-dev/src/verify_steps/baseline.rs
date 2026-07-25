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
        Step::command("rustfmt check", "cargo", vec!["fmt", "--check"])
            .with_timeout(Duration::from_secs(120)),
        Step::command(
            "source line cap check",
            "cargo",
            vec!["run", "-p", "acacia-dev", "--", "line-cap"],
        )
        .with_timeout(Duration::from_secs(120)),
        Step::command(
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
        Step::command(
            "dev runner unit tests",
            "cargo",
            vec!["test", "-p", "acacia-dev"],
        )
        .with_timeout(Duration::from_secs(90)),
        Step::command(
            "editor crate unit and integration tests",
            "cargo",
            vec!["test", "-p", "acacia-editor"],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "editor runtime ordinary tests",
            "cargo",
            vec!["test", "-p", "acacia-editor-runtime"],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "editor shell unit tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--bin",
                "acacia-editor-shell",
                "--",
                "--test-threads=1",
            ],
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "editor CLI session tests",
            "cargo",
            vec!["test", "-p", "acacia-cli", "editor::"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "MCP protocol tests",
            "cargo",
            vec!["test", "-p", "acacia-editor-mcp"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "C# Engine tests",
            "dotnet",
            vec![
                "test",
                "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj",
                "--nologo",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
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
        .with_timeout(Duration::from_secs(300)),
        Step::command(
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
        .with_timeout(Duration::from_secs(300)),
        Step::command(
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
        .with_timeout(Duration::from_secs(300)),
        Step::command(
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
        .with_timeout(Duration::from_secs(300)),
        Step::command(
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
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "C# Editor tests",
            "dotnet",
            vec![
                "test",
                "dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj",
                "--nologo",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "C# Weaver tests",
            "dotnet",
            vec![
                "test",
                "dotnet/Acacia/Weaver/Tests/WeaverTests.csproj",
                "--nologo",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "generated FFI binding consistency",
            "cargo",
            vec!["run", "-p", "acacia-dev", "--", "check-bindgen"],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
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

pub(crate) fn editor_steps() -> Vec<Step> {
    vec![
        Step::command(
            "editor workflow tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "--test", "workflows"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor UX snapshot tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "--test", "ux_snapshots"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor CLI session tests",
            "cargo",
            vec!["test", "-p", "acacia-cli", "editor::"],
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

pub(crate) fn replay_steps() -> Vec<Step> {
    vec![
        Step::command(
            "editor protocol replay unit tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "protocol::tests::"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor route registry contract tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-protocol",
                "--test",
                "registry_contract",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor route registry architecture tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-protocol",
                "--test",
                "registry_architecture",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor route inventory and replay UX snapshot",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor",
                "--test",
                "ux_snapshots",
                "route_schema_and_session_replay",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor CLI replay tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-cli",
                "editor::session_log_records_replayable_requests_and_responses",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

pub(crate) fn ui_doc_steps() -> Vec<Step> {
    vec![Step::command(
        "UI document style and linked CSS UX snapshot",
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor",
            "--test",
            "ux_snapshots",
            "ui_document_style",
        ],
    )
    .with_timeout(Duration::from_secs(180))]
}

pub(crate) fn input_steps() -> Vec<Step> {
    vec![
        Step::command(
            "editor input route UX snapshot",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor",
                "--test",
                "ux_snapshots",
                "input_route",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        coreclr_no_run_step("CoreCLR input injection compile", "input_injection"),
    ]
}

pub(crate) fn viewport_steps() -> Vec<Step> {
    vec![
        Step::command(
            "UI canvas viewport pointer mapping",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-ui",
                "scaled_overlay_pointer_maps_viewport_position_to_canvas_layout",
            ],
        )
        .with_timeout(Duration::from_secs(180))
        .no_cache(),
        Step::command(
            "editor shell viewport reload model",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "reload_world_does_not_accumulate_entities",
            ],
        )
        .with_timeout(Duration::from_secs(600))
        .no_cache(),
        Step::command(
            "editor shell viewport command surface",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "execute_command_runs_builtins_on_preview_world",
            ],
        )
        .with_timeout(Duration::from_secs(180))
        .no_cache(),
    ]
}

pub(crate) fn tilemap_steps() -> Vec<Step> {
    vec![
        Step::command(
            "tilemap visible range tests",
            "cargo",
            vec!["test", "-p", "acacia-tilemap", "visible_range"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "tilemap frame prep tests",
            "cargo",
            vec!["test", "-p", "acacia-tilemap", "frame_prep"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "tilemap isometric picking tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "isometric_cell_from_local_picks_the_containing_diamond",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "tilemap end-to-end viewport tests",
            "cargo",
            vec!["test", "-p", "acacia-tilemap", "--test", "end_to_end"],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "tilemap collision integration tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--test",
                "collision_integration",
                "--features",
                "physics-2d",
            ],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "tilemap shader parse tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--test",
                "shader_parse",
                "--features",
                "shader-authoring",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

pub(crate) fn physics_steps() -> Vec<Step> {
    vec![
        Step::command(
            "physics 3D API tests",
            "cargo",
            vec!["test", "-p", "acacia-physics3d"],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "physics 2D API tests",
            "cargo",
            vec!["test", "-p", "acacia-physics2d"],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "physics 3D rapier backend phase-gate tests",
            "cargo",
            vec!["test", "-p", "acacia-physics3d-rapier"],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "physics 2D rapier backend phase-gate tests",
            "cargo",
            vec!["test", "-p", "acacia-physics2d-rapier"],
        )
        .with_timeout(Duration::from_secs(300)),
    ]
}

pub(crate) fn acceptance_steps() -> Vec<Step> {
    vec![Step::command(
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
    .with_timeout(Duration::from_secs(600))]
}

pub(crate) fn coreclr_steps() -> Vec<Step> {
    let mut steps = coreclr_no_run_steps();
    steps.extend([
        isolated_coreclr_step(
            "CoreCLR scripted play",
            "scripted_play",
            "coreclr_script_executes_and_mutates_transform",
        ),
        isolated_coreclr_step(
            "CoreCLR input injection",
            "input_injection",
            "injected_keys_reach_a_script_via_the_keyboard_api",
        ),
    ]);
    steps
}

pub(crate) fn coreclr_no_run_steps() -> Vec<Step> {
    vec![
        coreclr_no_run_step("CoreCLR scripted play compile", "scripted_play"),
        coreclr_no_run_step("CoreCLR input injection compile", "input_injection"),
    ]
}

pub(crate) fn coreclr_no_run_step(name: &'static str, test_file: &'static str) -> Step {
    Step::command(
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
    .with_timeout(Duration::from_secs(180))
}

pub(crate) fn isolated_coreclr_step(
    name: &'static str,
    test_file: &'static str,
    test_name: &'static str,
) -> Step {
    Step::command(
        name,
        "cargo",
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
    )
    .with_env("RUST_TEST_THREADS", "1")
    .with_env("ACACIA_VERIFY_STRICT_CORECLR", "1")
    .with_timeout(Duration::from_secs(300))
}
