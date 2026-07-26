#[cfg(windows)]
pub(crate) const IMPORT_FIXTURE_WORKER: &str =
    "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker.exe";
#[cfg(not(windows))]
pub(crate) const IMPORT_FIXTURE_WORKER: &str =
    "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker";

fn import_fixture_worker_step() -> Step {
    Step::command(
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
    .producing_workspace_executable(IMPORT_FIXTURE_WORKER)
    .with_timeout(Duration::from_secs(600))
}

fn fixture_backed_editor_test(
    name: &'static str,
    args: Vec<&'static str>,
    timeout: Duration,
) -> Step {
    Step::command(name, "cargo", args)
        .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)
        .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
        .with_timeout(timeout)
}

fn editor_workflow_test_step() -> Step {
    fixture_backed_editor_test(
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
        Duration::from_secs(180),
    )
}

fn editor_ux_snapshot_test_step() -> Step {
    fixture_backed_editor_test(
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
        Duration::from_secs(180),
    )
}

fn editor_cli_test_step() -> Step {
    fixture_backed_editor_test(
        "editor CLI session tests",
        vec![
            "test",
            "-p",
            "acacia-editor-cli",
            "--features",
            "import-worker-fixtures",
            "--lib",
        ],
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
        fixture_backed_editor_test(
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
            Duration::from_secs(180),
        ),
        fixture_backed_editor_test(
            "editor CLI replay tests",
            vec![
                "test",
                "-p",
                "acacia-editor-cli",
                "--features",
                "import-worker-fixtures",
                "editor::session_log_records_replayable_requests_and_responses",
            ],
            Duration::from_secs(180),
        ),
    ]
}

pub(crate) fn ui_doc_steps() -> Vec<Step> {
    vec![
        import_fixture_worker_step(),
        fixture_backed_editor_test(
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
            Duration::from_secs(180),
        ),
    ]
}

pub(crate) fn input_steps() -> Vec<Step> {
    vec![
        import_fixture_worker_step(),
        fixture_backed_editor_test(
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
            Duration::from_secs(180),
        ),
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
