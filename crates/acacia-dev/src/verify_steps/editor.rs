const PLAY_CHILD_FIXTURE: &str = "target/acacia-dev/play-child-fixture/debug/acacia-play-child";

fn play_child_fixture_step() -> Step {
    Step::command(
        "editor.play-child-fixture",
        "compiled Play child fixture",
        "cargo",
        vec![
            "build",
            "-p",
            "acacia-play-child",
            "--bin",
            "acacia-play-child",
            "--target-dir",
            "target/acacia-dev/play-child-fixture",
        ],
    )
    .with_artifact_evidence()
    .requiring_host(HostPlatform::UnixDesktop)
    .without_env("CARGO_BUILD_TARGET")
    .producing_workspace_executable(PLAY_CHILD_FIXTURE)
    .with_timeout(Duration::from_secs(1_200))
}

fn import_fixture_worker_step() -> Step {
    let mut args = IMPORT_FIXTURE_WORKER_BUILD_ARGS.to_vec();
    args.extend([
        "--target-dir",
        "target/acacia-dev/import-fixture-worker",
    ]);
    Step::command(
        "import.fixture-worker",
        "import fixture worker",
        "cargo",
        args,
    )
    .with_artifact_evidence()
    .with_env(FIXTURE_DEBUGINFO_ENV, "0")
    .producing_workspace_executable(IMPORT_FIXTURE_WORKER)
    .with_timeout(Duration::from_secs(600))
}

fn fixture_backed_editor_test(
    id: &'static str,
    name: &'static str,
    args: Vec<&'static str>,
    selection: LibtestSelection,
    suite: LibtestSuite,
    timeout: Duration,
) -> Step {
    libtest_step(id, name, args, selection, vec![suite])
        .requiring_host(HostPlatform::UnixDesktop)
        .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)
        .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
        .with_timeout(timeout)
}

fn fixture_backed_editor_package_test(
    id: &'static str,
    name: &'static str,
    args: Vec<&'static str>,
    selection: LibtestSelection,
    required_suites: Vec<LibtestSuite>,
    timeout: Duration,
) -> Step {
    libtest_step(id, name, args, selection, required_suites)
        .requiring_host(HostPlatform::UnixDesktop)
        .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)
        .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
        .with_timeout(timeout)
}

fn editor_workflow_test_step() -> Step {
    fixture_backed_editor_test(
        "editor.workflows",
        "editor workflow tests",
        vec![
            "test",
            "-p",
            "acacia-editor",
            "--features",
            "import-worker-fixtures",
            "--test",
            "workflows",
        ],
        LibtestSelection::new(None, false, false),
        LibtestSuite::new(
            "acacia-editor",
            CargoTestTarget::IntegrationTest("workflows"))
        ,
        Duration::from_secs(180),
    )
}

fn editor_ux_snapshot_test_step() -> Step {
    fixture_backed_editor_test(
        "editor.ux-snapshots",
        "editor UX snapshot tests",
        vec![
            "test",
            "-p",
            "acacia-editor",
            "--features",
            "import-worker-fixtures",
            "--test",
            "ux_snapshots",
        ],
        LibtestSelection::new(None, false, false),
        LibtestSuite::new(
            "acacia-editor",
            CargoTestTarget::IntegrationTest("ux_snapshots")
        ),
        Duration::from_secs(180),
    )
}

fn editor_cli_test_step() -> Step {
    fixture_backed_editor_test(
        "editor.cli-session",
        "editor CLI session tests",
        vec![
            "test",
            "-p",
            "acacia-editor-cli",
            "--features",
            "import-worker-fixtures",
            "--lib",
        ],
        LibtestSelection::new(None, false, false),
        LibtestSuite::new(
            "acacia-editor-cli",
            CargoTestTarget::Lib)
        ,
        // Covers queueing on cargo's artifact-directory lock while
        // concurrent steps hold it.
        Duration::from_secs(1_200),
    )
    .with_workspace_env("ACACIA_PLAY_CHILD_PATH", PLAY_CHILD_FIXTURE)
    .requiring_workspace_executable(PLAY_CHILD_FIXTURE)
}

pub(crate) fn editor_steps() -> Vec<Step> {
    vec![
        import_fixture_worker_step(),
        play_child_fixture_step(),
        editor_managed_declarations_step(),
        editor_declaration_reload_step(),
        editor_workflow_test_step(),
        editor_ux_snapshot_test_step(),
        editor_cli_test_step(),
    ]
}

pub(crate) fn replay_steps() -> Vec<Step> {
    vec![
        import_fixture_worker_step(),
        libtest_step(
            "replay.protocol-unit",
            "editor protocol replay unit tests",
            vec!["test", "-p", "acacia-editor", "protocol::tests::"],
            LibtestSelection::new(Some("protocol::tests::"), false, false).with_package_wide(true),
            vec![
                LibtestSuite::new(
                    "acacia-editor",
                    CargoTestTarget::Lib)
                ,
                empty_libtest_suite(
                    "acacia-editor",
                    CargoTestTarget::IntegrationTest("hud_corpus_round_trip"),
                ),
                empty_libtest_suite(
                    "acacia-editor",
                    CargoTestTarget::IntegrationTest("headless_panel_consumer"),
                ),
            ],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(180)),
        nextest_step(
            "replay.route-registry-contract",
            "editor route registry contract tests",
            vec![
                "nextest",
                "run",
                "-p",
                "acacia-editor-protocol",
                "--test",
                "registry_contract",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-editor-protocol",
                CargoTestTarget::IntegrationTest("registry_contract"))
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        nextest_step(
            "replay.route-registry-architecture",
            "editor route registry architecture tests",
            vec![
                "nextest",
                "run",
                "-p",
                "acacia-editor-protocol",
                "--test",
                "registry_architecture",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-editor-protocol",
                CargoTestTarget::IntegrationTest("registry_architecture"))
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        fixture_backed_editor_test(
            "replay.route-inventory-snapshot",
            "editor route inventory and replay UX snapshot",
            vec![
                "test",
                "-p",
                "acacia-editor",
                "--features",
                "import-worker-fixtures",
                "--test",
                "ux_snapshots",
                "route_schema_and_session_replay",
            ],
            LibtestSelection::new(Some("route_schema_and_session_replay"), false, false),
            LibtestSuite::new(
                "acacia-editor",
                CargoTestTarget::IntegrationTest("ux_snapshots")),
            Duration::from_secs(180),
        ),
        fixture_backed_editor_package_test(
            "replay.cli-session-log",
            "editor CLI replay tests",
            vec![
                "test",
                "-p",
                "acacia-editor-cli",
                "--features",
                "import-worker-fixtures",
                "editor::tests::session_log_records_replayable_requests_and_responses",
            ],
            LibtestSelection::new(
                Some("editor::tests::session_log_records_replayable_requests_and_responses"),
                false,
                false,
            )
            .with_package_wide(true),
            vec![LibtestSuite::new(
                "acacia-editor-cli",
                CargoTestTarget::Lib)],
            Duration::from_secs(180),
        ),
    ]
}

pub(crate) fn ui_doc_steps() -> Vec<Step> {
    vec![
        import_fixture_worker_step(),
        fixture_backed_editor_test(
            "ui-doc.style-snapshot",
            "UI document style and linked CSS UX snapshot",
            vec![
                "test",
                "-p",
                "acacia-editor",
                "--features",
                "import-worker-fixtures",
                "--test",
                "ux_snapshots",
                "ui_document_style",
            ],
            LibtestSelection::new(Some("ui_document_style"), false, false),
            LibtestSuite::new(
                "acacia-editor",
                CargoTestTarget::IntegrationTest("ux_snapshots")),
            Duration::from_secs(180),
        ),
    ]
}

pub(crate) fn input_steps() -> Vec<Step> {
    vec![
        import_fixture_worker_step(),
        fixture_backed_editor_test(
            "input.route-snapshot",
            "editor input route UX snapshot",
            vec![
                "test",
                "-p",
                "acacia-editor",
                "--features",
                "import-worker-fixtures",
                "--test",
                "ux_snapshots",
                "input_route",
            ],
            LibtestSelection::new(Some("input_route"), false, false),
            LibtestSuite::new(
                "acacia-editor",
                CargoTestTarget::IntegrationTest("ux_snapshots")),
            Duration::from_secs(180),
        ),
        coreclr_no_run_step(
            "coreclr.input-injection-compile",
            "CoreCLR input injection compile",
            "input_injection",
        ),
    ]
}

pub(crate) fn viewport_steps() -> Vec<Step> {
    vec![
        libtest_step(
            "viewport.canvas-pointer-mapping",
            "UI canvas viewport pointer mapping",
            vec![
                "test",
                "-p",
                "acacia-ui",
                "scaled_overlay_pointer_maps_viewport_position_to_canvas_layout",
            ],
            LibtestSelection::new(
                Some("scaled_overlay_pointer_maps_viewport_position_to_canvas_layout"),
                false,
                false,
            )
            .with_package_wide(true),
            vec![LibtestSuite::new(
                "acacia-ui",
                CargoTestTarget::Lib)],
        )
        .with_timeout(Duration::from_secs(180))
        .no_cache(),
        nextest_step(
            "viewport.reload-model",
            "editor shell viewport reload model",
            vec![
                "nextest",
                "run",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "--features",
                "editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-ui",
                "reload_world_does_not_accumulate_entities",
            ],
            LibtestSelection::new(
                Some("reload_world_does_not_accumulate_entities"),
                false,
                false,
            ),
            vec![LibtestSuite::new(
                "acacia-editor-shell",
                CargoTestTarget::IntegrationTest("viewport_render"))],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(600))
        .no_cache(),
        nextest_step(
            "viewport.command-surface",
            "editor shell viewport command surface",
            vec![
                "nextest",
                "run",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "--features",
                "editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-ui",
                "play_overlay::execute_command_runs_builtins_on_preview_world",
            ],
            LibtestSelection::new(
                Some("play_overlay::execute_command_runs_builtins_on_preview_world"),
                false,
                false,
            ),
            vec![LibtestSuite::new(
                "acacia-editor-shell",
                CargoTestTarget::IntegrationTest("viewport_render"))],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(180))
        .no_cache(),
    ]
}
