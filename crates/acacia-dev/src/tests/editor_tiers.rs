#[test]
fn replay_tier_is_route_schema_and_session_focused() {
    let steps = replay_steps();
    assert_eq!(steps.len(), 6);
    assert_eq!(steps[0].name, "import fixture worker");
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"protocol::tests::")));
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"registry_contract")));
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"registry_architecture")));
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"route_schema_and_session_replay")));
    let cli = steps
        .iter()
        .find(|step| {
            step.args
                .contains(&"editor::tests::session_log_records_replayable_requests_and_responses")
        })
        .expect("replay tier should exercise the editor CLI session log");
    assert!(cli.args.contains(&"acacia-editor-cli"));
}

#[test]
fn ui_doc_and_input_tiers_are_focused_on_route_snapshots() {
    let ui_doc = ui_doc_steps();
    assert_eq!(ui_doc.len(), 2);
    assert_eq!(ui_doc[0].name, "import fixture worker");
    assert!(ui_doc.iter().any(|step| {
        step.args.contains(&"ux_snapshots") && step.args.contains(&"ui_document_style")
    }));

    let input = input_steps();
    assert_eq!(input.len(), 3);
    assert_eq!(input[0].name, "import fixture worker");
    assert!(input.iter().any(|step| step.args.contains(&"input_route")));
    assert!(input
        .iter()
        .any(|step| step.args.contains(&"input_injection") && step.args.contains(&"--no-run")));
}

#[test]
fn editor_tier_builds_and_requires_the_exact_fixture_worker() {
    let steps = editor_steps();
    assert_eq!(
        steps
            .iter()
            .map(|step| step.id.as_str())
            .collect::<Vec<_>>(),
        [
            "import.fixture-worker",
            "editor.play-child-fixture",
            "editor.managed-declarations",
            "editor.declaration-reload",
            "editor.workflows",
            "editor.ux-snapshots",
            "editor.cli-session",
        ]
    );
    let producer = &steps[0];
    assert_eq!(producer.name, "import fixture worker");
    assert_eq!(
        producer.args,
        ["run", "-p", "acacia-dev", "--", "fixture", "import-worker"]
    );
    assert_eq!(producer.produced_artifacts.len(), 1);
    assert_eq!(producer.produced_artifacts[0].path, IMPORT_FIXTURE_WORKER);
    assert_eq!(
        producer.produced_artifacts[0].kind,
        ArtifactKind::Executable
    );

    let play_child = &steps[1];
    assert_eq!(play_child.id.as_str(), "editor.play-child-fixture");
    assert_eq!(
        play_child.args,
        ["run", "-p", "acacia-dev", "--", "fixture", "play-child"]
    );
    assert_eq!(play_child.produced_artifacts.len(), 1);
    let child_artifact = play_child.produced_artifacts[0].clone();
    assert_eq!(child_artifact.kind, ArtifactKind::Executable);

    let managed = &steps[2];
    assert_eq!(managed.program, "dotnet");
    assert_eq!(
        managed.kind,
        StepKind::HostRequired(HostPlatform::UnixDesktop)
    );
    assert_eq!(
        managed.produced_artifacts.iter().map(|artifact| (artifact.path, artifact.kind)).collect::<Vec<_>>(),
        [
            ("target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug/Acacia.Editor.dll", ArtifactKind::File),
            ("target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug/Acacia.Engine.dll", ArtifactKind::File),
            ("target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug/Acacia.Editor.runtimeconfig.json", ArtifactKind::File),
        ]
    );
    assert!(managed.required_artifacts.is_empty());
    assert!(managed.workspace_env.is_empty());

    for consumer in &steps[3..] {
        assert_eq!(
            consumer.kind,
            StepKind::HostRequired(HostPlatform::UnixDesktop)
        );
        assert!(consumer.args.contains(&"--features"));
        assert!(consumer.args.contains(&"import-worker-fixtures"));
        let mut environment = vec![("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)];
        let mut artifacts = vec![producer.produced_artifacts[0].clone()];
        if matches!(
            consumer.id.as_str(),
            "editor.cli-session" | "editor.declaration-reload"
        ) {
            environment.push(("ACACIA_PLAY_CHILD_PATH", child_artifact.path));
            artifacts.push(child_artifact.clone());
        }
        if consumer.id.as_str() == "editor.declaration-reload" {
            environment.push((
                "ACACIA_EDITOR_DOTNET_DIR",
                "target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug",
            ));
            artifacts.extend(managed.produced_artifacts.iter().cloned());
        }
        assert_eq!(consumer.workspace_env, environment);
        assert_eq!(consumer.required_artifacts, artifacts);
    }
    assert_eq!(
        steps.last().unwrap().args,
        vec![
            "test",
            "-p",
            "acacia-editor-cli",
            "--features",
            "import-worker-fixtures",
            "--lib"
        ]
    );
}

#[test]
fn fast_tier_executes_feature_gated_editor_contracts() {
    let steps = fast_steps();
    let producer_index = steps
        .iter()
        .position(|step| step.name == "import fixture worker")
        .expect("fast tier must build the fixture worker");
    let editor_index = steps
        .iter()
        .position(|step| step.name == "editor crate unit and integration tests")
        .expect("fast tier must run editor tests");
    assert!(producer_index < editor_index);
    let editor = &steps[editor_index];
    assert_eq!(
        editor.kind,
        StepKind::HostRequired(HostPlatform::UnixDesktop)
    );
    let feature_index = editor
        .args
        .iter()
        .position(|argument| *argument == "--features")
        .expect("editor tests must select their required features");
    assert!(editor.args[feature_index + 1]
        .split(',')
        .any(|feature| feature == "import-worker-fixtures"));
    assert_eq!(editor.required_artifacts[0].path, IMPORT_FIXTURE_WORKER);
    for name in [
        "dev tooling baseline clippy",
        "dev runner unit tests",
        "editor baseline clippy",
        "editor runtime ordinary tests",
        "editor shell unit tests",
        "editor CLI session tests",
        "MCP protocol tests",
        "C# Editor tests",
    ] {
        let step = steps
            .iter()
            .find(|step| step.name == name)
            .unwrap_or_else(|| panic!("fast tier must contain {name}"));
        assert_eq!(step.kind, StepKind::HostRequired(HostPlatform::UnixDesktop));
    }
}

/// Both the handler suites and the executable transport tests must contribute
/// evidence whenever a tier selects MCP verification.
#[test]
fn fast_and_platform_tiers_cover_mcp_handler_and_process_targets() {
    for steps in [fast_steps(), mac_steps(), linux_steps()] {
        let mcp = steps
            .iter()
            .find(|step| step.id.as_str() == "fast.editor-mcp-tests")
            .expect("every tier extending the fast steps must run the MCP tests");
        assert_eq!(mcp.program, "cargo");
        assert_eq!(mcp.args, vec!["test", "-p", "acacia-editor-mcp"]);
        // The stdio suites drive a Unix domain socket and the HTTP suite binds a
        // loopback listener, so this step needs a host class, not a toolchain.
        assert_eq!(mcp.kind, StepKind::HostRequired(HostPlatform::UnixDesktop));
        let EvidencePolicy::LibtestTarget(target) = &mcp.evidence_policy else {
            panic!("the MCP step must carry libtest evidence: {mcp:?}");
        };
        assert_eq!(target.packages, vec!["acacia-editor-mcp"]);
        assert_eq!(
            target.required_suites,
            vec![
                LibtestSuite::new(
                    "acacia-editor-mcp",
                    CargoTestTarget::Bin("acacia-editor-mcp"),
                )
                .unix_only(),
                LibtestSuite::new(
                    "acacia-editor-mcp",
                    CargoTestTarget::IntegrationTest("transports"),
                )
                .unix_only(),
            ]
        );
        // Cargo must report every package target against a required suite.
        assert!(target.selection.package_wide);
        assert_eq!(target.selection.filter, None);
        assert_eq!(
            mcp.workspace_env,
            vec![("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)]
        );
        assert_eq!(mcp.required_artifacts.len(), 1);
        assert_eq!(mcp.required_artifacts[0].path, IMPORT_FIXTURE_WORKER);
        assert_eq!(mcp.required_artifacts[0].kind, ArtifactKind::Executable);
    }
}

#[test]
fn fast_tier_executes_nonfatal_runtime_diagnostic_contract() {
    let runtime = fast_steps()
        .into_iter()
        .find(|step| step.name == "runtime pending-script diagnostic contract")
        .expect("fast tier must exercise nonfatal pending-script routing");
    assert!(runtime.args.contains(&"--no-default-features"));
    assert!(runtime.args.contains(&"scripting-rs"));
    assert!(runtime
        .args
        .contains(&"pending_script_diagnostics::tests::"));
}

#[test]
fn fast_tier_executes_import_rejection_contracts() {
    let steps = fast_steps();
    let default_surface = steps
        .iter()
        .find(|step| step.name == "default-feature import format contracts")
        .expect("fast tier must exercise import CLI defaults");
    assert!(default_surface.args.contains(&"acacia-import-cli"));
    assert!(default_surface.args.contains(&"--no-default-features"));
    assert!(
        !default_surface.args.iter().any(|arg| arg.contains("png")),
        "the package target must execute its whole default test surface"
    );

    let atlas = steps
        .iter()
        .find(|step| step.name == "sprite atlas option rejection contract")
        .expect("fast tier must reject ignored atlas options");
    assert!(atlas.args.contains(
        &"sprite_atlas_importer::tests::unsupported_atlas_options_are_rejected_instead_of_ignored"
    ));
    assert!(atlas.args.contains(&"--exact"));
}

#[test]
fn viewport_tier_stays_headless_and_model_focused() {
    let steps = viewport_steps();
    assert_eq!(steps.len(), 3);
    let pointer_mapping = steps
        .iter()
        .find(|step| {
            step.args
                .contains(&"scaled_overlay_pointer_maps_viewport_position_to_canvas_layout")
        })
        .expect("viewport verification must retain the runtime UI mapping contract");
    assert_eq!(pointer_mapping.kind, StepKind::Command);
    for editor_step in steps
        .iter()
        .filter(|step| step.args.contains(&"acacia-editor-shell"))
    {
        assert_eq!(
            editor_step.kind,
            StepKind::HostRequired(HostPlatform::UnixDesktop)
        );
    }
    let reload = steps
        .iter()
        .find(|step| {
            step.args
                .contains(&"reload_world_does_not_accumulate_entities")
        })
        .expect("viewport verification must exercise world reload");
    assert_eq!(reload.timeout, Duration::from_secs(600));
    assert!(steps.iter().any(|step| step
        .args
        .contains(&"play_overlay::execute_command_runs_builtins_on_preview_world")));
}
