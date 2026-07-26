#[cfg(windows)]
pub(crate) const IMPORT_FIXTURE_WORKER: &str =
    "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker.exe";
#[cfg(not(windows))]
pub(crate) const IMPORT_FIXTURE_WORKER: &str =
    "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker";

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
    .with_evidence(EvidencePolicy::ArtifactInspection)
    .producing_workspace_executable(IMPORT_FIXTURE_WORKER)
    .with_timeout(Duration::from_secs(600))
}

fn fixture_backed_editor_test(
    id: &'static str,
    name: &'static str,
    args: Vec<&'static str>,
    filter: Option<&'static str>,
    required_tests: Vec<&'static str>,
    minimum_executed: usize,
    timeout: Duration,
) -> Step {
    libtest_step(
        id,
        name,
        args,
        filter,
        required_tests,
        minimum_executed,
    )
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
        None,
        vec![],
        1,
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
        None,
        vec![],
        1,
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
        None,
        vec![],
        1,
        Duration::from_secs(180),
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
            Some("protocol::tests::"),
            vec![],
            1,
        )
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
            None,
            vec![],
            1,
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
            None,
            vec![],
            1,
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
            Some("route_schema_and_session_replay"),
            vec![],
            1,
            Duration::from_secs(180),
        ),
        fixture_backed_editor_test(
            "replay.cli-session-log",
            "editor CLI replay tests",
            vec![
                "test",
                "-p",
                "acacia-editor-cli",
                "--features",
                "import-worker-fixtures",
                "editor::session_log_records_replayable_requests_and_responses",
            ],
            Some("editor::session_log_records_replayable_requests_and_responses"),
            vec![],
            1,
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
            Some("ui_document_style"),
            vec![],
            1,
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
            Some("input_route"),
            vec![],
            1,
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
            Some("scaled_overlay_pointer_maps_viewport_position_to_canvas_layout"),
            vec![],
            1,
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
                "reload_world_does_not_accumulate_entities",
            ],
            Some("reload_world_does_not_accumulate_entities"),
            vec![],
            1,
        )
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
                "execute_command_runs_builtins_on_preview_world",
            ],
            Some("execute_command_runs_builtins_on_preview_world"),
            vec![],
            1,
        )
        .with_timeout(Duration::from_secs(180))
        .no_cache(),
    ]
}
