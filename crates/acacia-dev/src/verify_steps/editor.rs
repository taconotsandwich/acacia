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
