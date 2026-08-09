fn import_fixture_worker_step() -> Step {
    Step::command(
        "import.fixture-worker",
        "import fixture worker",
        "cargo",
        vec![
            "build",
            "-p",
            "acacia-import",
            "--bin",
            "acacia-import-worker",
            "--features",
            "import-worker-fixtures",
            "--target-dir",
            "target/acacia-dev/import-fixture-worker",
        ],
    )
    .with_artifact_evidence()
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
            CargoTestTarget::IntegrationTest("workflows"),
            vec!["headless_world::headless_host_world_asset_and_console_routes_workflow"],
            6,
        )
        .with_passed_inventory_digest(
            "426df199d4de5d3b8ed36dccdb73758859720e22de03d4a3bda4a06788f172fa",
        ),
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
            CargoTestTarget::IntegrationTest("ux_snapshots"),
            vec!["routes::route_schema_and_session_replay_ux_contract_snapshot"],
            9,
        )
        .with_passed_inventory_digest(
            "65720844aea2bacb7a7a5a440b456b84b7c2b42664564a5899962577a6592e8b",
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
            CargoTestTarget::Lib,
            vec!["editor::inspect::tests::inspect_runs_one_headless_frame_for_core_sample"],
            7,
        )
        .with_passed_inventory_digest(
            "defddcb963ddfd6912308381b247bd03f88cb8f688e1cb6c9a1bedc3c8f56936",
        ),
        Duration::from_secs(300),
    )
}

pub(crate) fn editor_steps() -> Vec<Step> {
    vec![
        import_fixture_worker_step(),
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
                    CargoTestTarget::Lib,
                    vec!["protocol::tests::session_dispatch_rejects_old_and_bad_shapes"],
                    3,
                )
                .with_passed_inventory_digest(
                    "ad72819b78768984b1d7feb9027e26040ec116ce55b05e0596112dbb0d85b3c8",
                ),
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
        libtest_step(
            "replay.route-registry-contract",
            "editor route registry contract tests",
            vec![
                "test",
                "-p",
                "acacia-editor-protocol",
                "--test",
                "registry_contract",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-editor-protocol",
                CargoTestTarget::IntegrationTest("registry_contract"),
                vec!["live_render_dimensions_are_an_all_or_none_pair"],
                4,
            )
            .with_passed_inventory_digest(
                "e18ca5c4ff0609ceff29212b9064e77d10c3745716a65b41ac1d03ba057fb88e",
            )],
        )
        .with_timeout(Duration::from_secs(180)),
        libtest_step(
            "replay.route-registry-architecture",
            "editor route registry architecture tests",
            vec![
                "test",
                "-p",
                "acacia-editor-protocol",
                "--test",
                "registry_architecture",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-editor-protocol",
                CargoTestTarget::IntegrationTest("registry_architecture"),
                vec!["production_rust_route_literals_live_only_in_the_protocol_registry"],
                3,
            )
            .with_passed_inventory_digest(
                "10b1f57a43721c66f11fcf01566fa182a7da3359b4169e679d6a86d8b6abb2a0",
            )],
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
                CargoTestTarget::IntegrationTest("ux_snapshots"),
                vec!["routes::route_schema_and_session_replay_ux_contract_snapshot"],
                1,
            ),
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
                CargoTestTarget::Lib,
                vec!["editor::tests::session_log_records_replayable_requests_and_responses"],
                1,
            )],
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
                CargoTestTarget::IntegrationTest("ux_snapshots"),
                vec!["ui_style::ui_document_style_route_validation_snapshot"],
                1,
            ),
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
                CargoTestTarget::IntegrationTest("ux_snapshots"),
                vec!["input::input_route_validation_snapshot"],
                1,
            ),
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
                CargoTestTarget::Lib,
                vec![
                    "systems::tests::scaled_overlay_pointer_maps_viewport_position_to_canvas_layout",
                ],
                1,
            )],
        )
        .with_timeout(Duration::from_secs(180))
        .no_cache(),
        libtest_step(
            "viewport.reload-model",
            "editor shell viewport reload model",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "--features",
                "editor-package-acacia-editor,editor-package-acacia-render2d,editor-package-acacia-render3d,editor-package-acacia-ui",
                "reload_world_does_not_accumulate_entities",
            ],
            LibtestSelection::new(
                Some("reload_world_does_not_accumulate_entities"),
                false,
                false,
            ),
            vec![LibtestSuite::new(
                "acacia-editor-shell",
                CargoTestTarget::IntegrationTest("viewport_render"),
                vec!["reload_world_does_not_accumulate_entities"],
                1,
            )],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(600))
        .no_cache(),
        libtest_step(
            "viewport.command-surface",
            "editor shell viewport command surface",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "--features",
                "editor-package-acacia-editor,editor-package-acacia-render2d,editor-package-acacia-render3d,editor-package-acacia-ui",
                "play_overlay::execute_command_runs_builtins_on_preview_world",
            ],
            LibtestSelection::new(
                Some("play_overlay::execute_command_runs_builtins_on_preview_world"),
                false,
                false,
            ),
            vec![LibtestSuite::new(
                "acacia-editor-shell",
                CargoTestTarget::IntegrationTest("viewport_render"),
                vec!["play_overlay::execute_command_runs_builtins_on_preview_world"],
                1,
            )],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(180))
        .no_cache(),
    ]
}
