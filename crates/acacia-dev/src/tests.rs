use super::*;
use acacia_engine_packages::feature_sync::resolve_editor_build_plan;

#[test]
fn parses_verify_tiers() {
    assert_eq!(VerifyTier::parse("fast").unwrap(), VerifyTier::Fast);
    assert_eq!(VerifyTier::parse("replay").unwrap(), VerifyTier::Replay);
    assert_eq!(
        VerifyTier::parse("route-schema").unwrap(),
        VerifyTier::Replay
    );
    assert_eq!(VerifyTier::parse("ui-doc").unwrap(), VerifyTier::UiDoc);
    assert_eq!(VerifyTier::parse("ui-document").unwrap(), VerifyTier::UiDoc);
    assert_eq!(VerifyTier::parse("input").unwrap(), VerifyTier::Input);
    assert_eq!(VerifyTier::parse("play-input").unwrap(), VerifyTier::Input);
    assert_eq!(VerifyTier::parse("viewport").unwrap(), VerifyTier::Viewport);
    assert_eq!(VerifyTier::parse("canvas").unwrap(), VerifyTier::Viewport);
    assert_eq!(VerifyTier::parse("tilemap").unwrap(), VerifyTier::Tilemap);
    assert_eq!(VerifyTier::parse("physics").unwrap(), VerifyTier::Physics);
    assert_eq!(VerifyTier::parse("physics2d").unwrap(), VerifyTier::Physics);
    assert_eq!(VerifyTier::parse("physics3d").unwrap(), VerifyTier::Physics);
    assert_eq!(
        VerifyTier::parse("gpu-runtime").unwrap(),
        VerifyTier::GpuRuntime
    );
    assert_eq!(
        VerifyTier::parse("readback-gpu").unwrap(),
        VerifyTier::GpuReadback
    );
    assert_eq!(
        VerifyTier::parse("shell-gpu").unwrap(),
        VerifyTier::GpuShell
    );
    assert_eq!(
        VerifyTier::parse("verify-ui-linux").unwrap(),
        VerifyTier::UiLinux
    );
    assert_eq!(VerifyTier::parse("linux-ui").unwrap(), VerifyTier::UiLinux);
    assert_eq!(VerifyTier::parse("ui-mac").unwrap(), VerifyTier::UiMac);
    assert_eq!(VerifyTier::parse("macos-ui").unwrap(), VerifyTier::UiMac);
    assert_eq!(VerifyTier::parse("dogfood").unwrap(), VerifyTier::Dogfood);
    assert_eq!(
        VerifyTier::parse("dogfood-runtime").unwrap(),
        VerifyTier::DogfoodRuntime
    );
    assert_eq!(
        VerifyTier::parse("chess-runtime").unwrap(),
        VerifyTier::DogfoodRuntime
    );
    assert_eq!(
        VerifyTier::parse("build-matrix").unwrap(),
        VerifyTier::BuildMatrix
    );
    assert_eq!(
        VerifyTier::parse("player-builds").unwrap(),
        VerifyTier::BuildMatrix
    );
    assert_eq!(
        VerifyTier::parse("device-smoke").unwrap(),
        VerifyTier::DeviceSmoke
    );
    assert_eq!(
        VerifyTier::parse("sim-smoke").unwrap(),
        VerifyTier::DeviceSmoke
    );
    assert_eq!(VerifyTier::parse("macos").unwrap(), VerifyTier::Mac);
    assert_eq!(VerifyTier::parse("linux").unwrap(), VerifyTier::Linux);
    assert_eq!(VerifyTier::parse("android").unwrap(), VerifyTier::Android);
    assert_eq!(VerifyTier::parse("all").unwrap(), VerifyTier::AllAvailable);
    assert_eq!(
        VerifyTier::parse("all-available").unwrap(),
        VerifyTier::AllAvailable
    );
    assert_eq!(
        VerifyTier::parse("all-strict").unwrap(),
        VerifyTier::AllStrict
    );
}

#[test]
fn parses_verify_runner_options() {
    let options = VerifyOptions::parse(vec![
        "editor".into(),
        "--json".into(),
        "--keep-going".into(),
        "--only".into(),
        "snapshot".into(),
        "--skip=slow".into(),
        "--timeout=7".into(),
        "--log-dir".into(),
        "target/custom-logs".into(),
    ])
    .unwrap();

    assert_eq!(options.tier, VerifyTier::Editor);
    assert!(options.json);
    assert!(options.keep_going);
    assert_eq!(options.only, vec!["snapshot"]);
    assert_eq!(options.skip, vec!["slow"]);
    assert_eq!(options.timeout_override, Some(Duration::from_secs(7)));
    assert_eq!(options.log_dir, Some(PathBuf::from("target/custom-logs")));
}

#[test]
fn rejects_bad_verify_runner_options() {
    assert!(VerifyOptions::parse(vec!["--timeout=0".into()]).is_err());
    assert!(VerifyOptions::parse(vec!["--timeout".into()]).is_err());
    assert!(VerifyOptions::parse(vec!["--only".into()]).is_err());
    assert!(VerifyOptions::parse(vec!["--log-dir".into()]).is_err());
}

#[test]
fn parses_editor_build_plan_options() {
    let options = EditorBuildPlanOptions::parse(vec![
        "--engine-profile=2d".into(),
        "--manifest-out".into(),
        "target/editor-package-build.json".into(),
        "--shell".into(),
    ])
    .unwrap();

    assert_eq!(options.engine_profile, "2d");
    assert_eq!(
        options.manifest_out,
        Some(PathBuf::from("target/editor-package-build.json"))
    );
    assert_eq!(options.format, EditorBuildPlanFormat::Shell);
}

#[test]
fn parses_engine_package_sync_options() {
    let check = EnginePackageSyncOptions::parse(vec!["--check".into()]).unwrap();
    assert!(!check.write);
    assert!(!check.json);

    let write = EnginePackageSyncOptions::parse(vec!["--write".into(), "--json".into()]).unwrap();
    assert!(write.write);
    assert!(write.json);
    assert!(EnginePackageSyncOptions::parse(vec!["--bogus".into()]).is_err());
}

#[test]
fn build_bundle_dispatch_prints_help_without_building() {
    assert!(run(vec!["build-bundle".into(), "--help".into()]).is_ok());
}

#[test]
fn editor_build_plan_resolves_named_toml_profile() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let profile_root = editor_build_profile_root(&workspace);

    let plan = resolve_editor_build_plan(&profile_root, "2d").unwrap();

    assert_eq!(plan.source, "profile");
    assert_eq!(plan.mode, "2d");
    assert_eq!(plan.profile_name, Some("2D Editor".to_string()));
    assert!(plan.packages.contains("acacia-render"));
    assert!(plan.packages.contains("acacia-render2d"));
    assert!(!plan.packages.contains("acacia-render3d"));
    assert_eq!(plan.manifest.mode, "2d");
    let features = editor_cargo_features_for_packages(&plan.packages);
    assert!(features.contains(&"editor-package-acacia-render2d".to_string()));
    assert!(!features.contains(&"editor-package-acacia-render3d".to_string()));
}

#[test]
fn editor_build_plan_resolves_custom_ui_package() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let profile_root = editor_build_profile_root(&workspace);

    let plan = resolve_editor_build_plan(&profile_root, "acacia-ui").unwrap();

    assert_eq!(plan.source, "custom");
    assert_eq!(plan.mode, "custom");
    assert_eq!(plan.profile_name, None);
    assert!(!plan.packages.contains("acacia-editor"));
    assert!(plan.packages.contains("acacia-render"));
    assert!(plan.packages.contains("acacia-ui"));
    assert!(!plan.packages.contains("acacia-render2d"));
    assert!(plan.bundle_artifacts.contains(&BundleArtifact::Cli));
    assert!(plan
        .bundle_artifacts
        .contains(&BundleArtifact::ManagedEngine));
    assert!(!plan
        .bundle_artifacts
        .contains(&BundleArtifact::ManagedEditor));
    assert!(!plan.bundle_artifacts.contains(&BundleArtifact::EditorShell));
    assert!(!plan.bundle_artifacts.contains(&BundleArtifact::Launcher));
    let features = editor_cargo_features_for_packages(&plan.packages);
    assert!(features.contains(&"editor-package-acacia-render".to_string()));
    assert!(features.contains(&"editor-package-acacia-ui".to_string()));
    assert!(!features.contains(&"editor-package-acacia-render2d".to_string()));
}

#[test]
fn editor_build_plan_resolves_package_lists() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let profile_root = editor_build_profile_root(&workspace);

    let plan = resolve_editor_build_plan(&profile_root, "acacia-render2d,acacia-ui").unwrap();

    assert_eq!(plan.source, "custom");
    assert_eq!(plan.mode, "custom");
    assert_eq!(plan.profile_name, None);
    assert!(!plan.packages.contains("acacia-editor"));
    assert!(plan.packages.contains("acacia-render2d"));
    assert!(plan.packages.contains("acacia-ui"));
    assert!(!plan.packages.contains("acacia-render3d"));
    assert!(!plan
        .bundle_artifacts
        .contains(&BundleArtifact::ManagedEditor));
    assert!(!plan.bundle_artifacts.contains(&BundleArtifact::EditorShell));
    assert!(!plan.bundle_artifacts.contains(&BundleArtifact::Launcher));
}

#[test]
fn editor_build_plan_resolves_explicit_editor_package_lists() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let profile_root = editor_build_profile_root(&workspace);

    let plan = resolve_editor_build_plan(&profile_root, "acacia-editor,acacia-render2d,acacia-ui")
        .unwrap();

    assert_eq!(plan.source, "custom");
    assert_eq!(plan.mode, "custom");
    assert_eq!(plan.profile_name, None);
    assert!(plan.packages.contains("acacia-editor"));
    assert!(plan.packages.contains("acacia-render2d"));
    assert!(plan.packages.contains("acacia-ui"));
    assert!(!plan.packages.contains("acacia-render3d"));
    assert!(plan
        .bundle_artifacts
        .contains(&BundleArtifact::ManagedEditor));
    assert!(plan.bundle_artifacts.contains(&BundleArtifact::EditorShell));
    assert!(plan.bundle_artifacts.contains(&BundleArtifact::Launcher));
}

#[test]
fn editor_build_plan_rejects_unknown_selection() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let profile_root = editor_build_profile_root(&workspace);

    let err = resolve_editor_build_plan(&profile_root, "does-not-exist").unwrap_err();

    assert!(err.contains("was not found"));
}

#[test]
fn fast_tier_is_a_baseline_repository_gate() {
    let steps = fast_steps();
    assert!(steps.iter().any(|step| step.name == "rustfmt check"));
    assert!(steps
        .iter()
        .any(|step| step.name == "editor baseline clippy"));
    assert!(steps
        .iter()
        .any(|step| step.name == "editor crate unit and integration tests"));
    assert!(steps
        .iter()
        .any(|step| step.name == "editor runtime ordinary tests"));
    assert!(steps
        .iter()
        .any(|step| step.name == "editor shell unit tests"));
    assert!(steps.iter().any(|step| step.name == "C# Engine tests"));
    let browser_network = steps
        .iter()
        .find(|step| step.name == "C# Engine browser network contract tests")
        .expect("fast verification must exercise browser network contracts");
    assert_eq!(browser_network.program, "dotnet");
    assert!(browser_network.args.contains(&"-p:AcaciaBrowser=true"));
    assert!(browser_network
        .args
        .contains(&"FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_"));
    assert!(steps
        .iter()
        .any(|step| step.name == "C# Engine package surface verification"));
    assert!(steps.iter().any(|step| step.name == "C# Editor tests"));
    assert!(steps.iter().any(|step| step.name == "C# Weaver tests"));
    assert!(steps
        .iter()
        .any(|step| step.name == "generated FFI binding consistency"));
    assert!(steps
        .iter()
        .any(|step| step.name == "engine package catalog consistency"));
}

#[test]
fn engine_weave_target_tracks_weaver_tool_as_an_incremental_input() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let project =
        std::fs::read_to_string(workspace.join("dotnet/Acacia/Engine/Acacia.Engine.csproj"))
            .unwrap();

    assert!(project.contains("Inputs=\"@(IntermediateAssembly);@(AcaciaWeaverTool)\""));
}

#[test]
fn parses_actions_options() {
    let options = ActionOptions::parse(vec!["--coverage".into(), "--json".into()]).unwrap();
    assert!(options.coverage);
    assert!(options.json);

    let help = ActionOptions::parse(vec!["help".into()]).unwrap();
    assert!(help.help);

    assert!(ActionOptions::parse(vec!["--bad".into()]).is_err());
}

#[test]
fn filters_verify_steps_by_name_command_and_args() {
    let steps = vec![
        Step::command("alpha unit", "cargo", vec!["test", "alpha"]),
        Step::command("beta render", "cargo", vec!["test", "viewport_render"]),
        Step::command("gamma shell", "sh", vec!["-c", "true"]),
    ];

    let only = filter_steps(steps.clone(), &["viewport".into()], &[]).unwrap();
    assert_eq!(only.len(), 1);
    assert_eq!(only[0].name, "beta render");

    let skipped = filter_steps(steps.clone(), &[], &["cargo".into()]).unwrap();
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].name, "gamma shell");

    assert!(filter_steps(steps, &["missing".into()], &[]).is_err());
}

#[test]
fn verify_plan_json_describes_selected_steps() {
    let options = VerifyOptions::parse(vec![
        "gpu".into(),
        "--dry-run".into(),
        "--json".into(),
        "--timeout=12".into(),
    ])
    .unwrap();
    let steps = filter_steps(options.tier.steps(), &["readback".into()], &[]).unwrap();
    let plan = verify_plan_json(options.tier, &steps, &options);

    assert_eq!(plan["tier"], "gpu");
    assert_eq!(plan["mode"], "dry-run");
    assert_eq!(plan["steps"].as_array().unwrap().len(), 1);
    assert_eq!(plan["steps"][0]["timeoutSeconds"], 12);
    assert_eq!(plan["steps"][0]["requires"], "headless");
}

#[test]
fn step_run_writes_stdout_and_stderr_logs() {
    let temp = tempfile::tempdir().unwrap();
    let step = Step::command(
        "controlled output",
        "sh",
        vec!["-c", "printf stdout-line; printf stderr-line >&2"],
    );

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    assert_eq!(report.outcome, StepOutcome::Passed);
    let stdout = std::fs::read_to_string(report.stdout_log.unwrap()).unwrap();
    let stderr = std::fs::read_to_string(report.stderr_log.unwrap()).unwrap();
    assert_eq!(stdout, "stdout-line");
    assert_eq!(stderr, "stderr-line");
}

#[test]
fn step_run_classifies_nonzero_exit() {
    let temp = tempfile::tempdir().unwrap();
    let step = Step::command("controlled failure", "sh", vec!["-c", "exit 7"]);

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 1,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    assert_eq!(
        report.outcome,
        StepOutcome::Failed("exit status 7".to_string())
    );
}

#[test]
fn step_run_classifies_timeout() {
    let temp = tempfile::tempdir().unwrap();
    let step = Step::command("controlled timeout", "sh", vec!["-c", "sleep 2"]);

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 2,
                timeout: Duration::from_secs(1),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    assert_eq!(
        report.outcome,
        StepOutcome::TimedOut(Duration::from_secs(1))
    );
}

#[cfg(unix)]
#[test]
fn step_timeout_stops_descendant_processes() {
    let temp = tempfile::tempdir().unwrap();
    let step = Step::command(
        "process tree timeout",
        "sh",
        vec![
            "-c",
            "i=0; while true; do i=$((i + 1)); printf '%s\\n' \"$i\" > heartbeat; sleep 0.1; done & wait",
        ],
    );

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 3,
                timeout: Duration::from_secs(1),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    assert_eq!(
        report.outcome,
        StepOutcome::TimedOut(Duration::from_secs(1))
    );
    std::thread::sleep(Duration::from_millis(100));
    let heartbeat = temp.path().join("heartbeat");
    let stopped_at = std::fs::read(&heartbeat).expect("heartbeat process should have started");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        std::fs::read(&heartbeat).unwrap(),
        stopped_at,
        "timed-out step left its heartbeat-writing descendant alive"
    );
}

#[cfg(unix)]
#[test]
fn step_failure_stops_descendant_processes() {
    let temp = tempfile::tempdir().unwrap();
    let step = Step::command(
        "process tree failure",
        "sh",
        vec![
            "-c",
            "i=0; while true; do i=$((i + 1)); printf '%s\\n' \"$i\" > heartbeat; sleep 0.1; done & while [ ! -s heartbeat ]; do sleep 0.01; done; exit 7",
        ],
    );

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 4,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    assert_eq!(
        report.outcome,
        StepOutcome::Failed("exit status 7".to_string())
    );
    std::thread::sleep(Duration::from_millis(100));
    let heartbeat = temp.path().join("heartbeat");
    let stopped_at = std::fs::read(&heartbeat).expect("heartbeat process should have started");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        std::fs::read(&heartbeat).unwrap(),
        stopped_at,
        "failed step left its heartbeat-writing descendant alive"
    );
}

#[test]
fn linux_x86_64_host_requirement_reports_unavailable_elsewhere() {
    let temp = tempfile::tempdir().unwrap();
    let step = Step::command("host-gated command", "sh", vec!["-c", "true"])
        .requiring_host(HostPlatform::LinuxX86_64);

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 3,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        assert_eq!(report.outcome, StepOutcome::Passed);
    } else {
        assert_eq!(
            report.outcome,
            StepOutcome::Unavailable(format!(
                "requires an x86_64 Linux host; current host is {} {}",
                std::env::consts::OS,
                std::env::consts::ARCH
            ))
        );
        assert!(report.stdout_log.is_none());
        assert!(report.stderr_log.is_none());
    }
}

#[test]
fn coreclr_steps_are_process_isolated() {
    let steps = coreclr_steps();
    assert_eq!(steps.len(), 4);
    let no_run = coreclr_no_run_steps();
    assert_eq!(no_run.len(), 2);
    for step in no_run {
        assert_eq!(step.program, "cargo");
        assert!(step.args.contains(&"--no-run"), "{}", step.name);
        assert!(!step.args.contains(&"--ignored"), "{}", step.name);
    }
    for step in steps
        .into_iter()
        .filter(|step| step.name.ends_with("play") || step.name.ends_with("injection"))
    {
        assert_eq!(step.program, "cargo");
        assert!(step.args.contains(&"--ignored"), "{}", step.name);
        assert!(step.args.contains(&"--exact"), "{}", step.name);
        assert!(step.args.contains(&"--test-threads=1"), "{}", step.name);
        assert!(step.env.contains(&("RUST_TEST_THREADS", "1")));
        assert!(step.env.contains(&("ACACIA_VERIFY_STRICT_CORECLR", "1")));
        assert!(step.timeout >= Duration::from_secs(300));
    }
}

#[test]
fn gpu_subtiers_match_combined_gpu_tier() {
    assert_eq!(gpu_runtime_steps().len(), 1);
    assert_eq!(gpu_readback_steps().len(), 1);
    assert_eq!(gpu_shell_steps().len(), 1);

    let combined = gpu_steps();
    assert_eq!(combined.len(), 3);
    assert_eq!(VerifyTier::GpuRuntime.steps(), gpu_runtime_steps());
    assert_eq!(VerifyTier::GpuReadback.steps(), gpu_readback_steps());
    assert_eq!(VerifyTier::GpuShell.steps(), gpu_shell_steps());
}

#[test]
fn replay_tier_is_route_schema_and_session_focused() {
    let steps = replay_steps();
    assert_eq!(steps.len(), 4);
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"protocol::tests::")));
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"route_descriptor_contract")));
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"route_schema_and_session_replay")));
    assert!(steps.iter().any(|step| step
        .args
        .contains(&"editor::session_log_records_replayable_requests_and_responses")));
}

#[test]
fn ui_doc_and_input_tiers_are_focused_on_route_snapshots() {
    let ui_doc = ui_doc_steps();
    assert_eq!(ui_doc.len(), 1);
    assert!(ui_doc[0].args.contains(&"ux_snapshots"));
    assert!(ui_doc[0].args.contains(&"ui_document_style"));

    let input = input_steps();
    assert_eq!(input.len(), 2);
    assert!(input.iter().any(|step| step.args.contains(&"input_route")));
    assert!(input
        .iter()
        .any(|step| step.args.contains(&"input_injection") && step.args.contains(&"--no-run")));
}

#[test]
fn viewport_tier_stays_headless_and_model_focused() {
    let steps = viewport_steps();
    assert_eq!(steps.len(), 3);
    assert!(steps.iter().all(|step| step.kind == StepKind::Command));
    assert!(steps.iter().any(|step| step
        .args
        .contains(&"scaled_overlay_pointer_maps_viewport_position_to_canvas_layout")));
    assert!(steps.iter().any(|step| step
        .args
        .contains(&"reload_world_does_not_accumulate_entities")));
    assert!(steps.iter().any(|step| step
        .args
        .contains(&"execute_command_runs_builtins_on_preview_world")));
}

#[test]
fn tilemap_tier_covers_viewport_prep_collision_and_shader_contracts() {
    let steps = tilemap_steps();
    assert_eq!(steps.len(), 6);
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"visible_range")));
    assert!(steps.iter().any(|step| step.args.contains(&"frame_prep")));
    assert!(steps.iter().any(|step| step
        .args
        .contains(&"isometric_cell_from_local_picks_the_containing_diamond")));
    assert!(steps.iter().any(|step| step.args.contains(&"end_to_end")));
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"collision_integration")));
    assert!(steps.iter().any(|step| step.args.contains(&"shader_parse")));
}

#[test]
fn physics_tier_gates_all_four_backend_crates() {
    let steps = physics_steps();
    assert_eq!(steps.len(), 4);
    for crate_name in [
        "acacia-physics3d",
        "acacia-physics2d",
        "acacia-physics3d-rapier",
        "acacia-physics2d-rapier",
    ] {
        assert!(
            steps
                .iter()
                .any(|step| step.args == vec!["test", "-p", crate_name]),
            "physics tier missing test step for {crate_name}"
        );
    }
    assert_eq!(VerifyTier::Physics.steps(), physics_steps());
    assert!(headless_validation_steps()
        .iter()
        .any(|step| step.args == vec!["test", "-p", "acacia-physics3d-rapier"]));
}

#[test]
fn feature_isolation_builds_single_dimension_physics_ffi() {
    let steps = feature_isolation_steps();
    for feature in ["acacia-physics2d", "acacia-physics3d"] {
        assert!(
            steps.iter().any(|step| step.args
                == vec![
                    "build",
                    "-p",
                    "acacia-scripting-ffi",
                    "--no-default-features",
                    "--features",
                    feature,
                ]),
            "feature isolation missing single-dimension scripting-ffi build for {feature}"
        );
    }
}

#[test]
fn feature_isolation_checks_single_dimension_editor_runtime() {
    let steps = feature_isolation_steps();
    for features in [
        "editor-package-acacia-editor,editor-package-acacia-physics2d",
        "editor-package-acacia-editor,editor-package-acacia-physics3d",
    ] {
        assert!(
            steps.iter().any(|step| step.args
                == vec![
                    "check",
                    "-p",
                    "acacia-editor-runtime",
                    "--no-default-features",
                    "--features",
                    features,
                ]),
            "feature isolation missing single-dimension editor-runtime check for {features}"
        );
    }
}

#[test]
fn tilemap_collision_integration_runs_with_physics_feature_enabled() {
    let collision = tilemap_steps()
        .into_iter()
        .find(|step| step.name == "tilemap collision integration tests")
        .expect("tilemap tier must gate collision_integration");
    assert!(collision.args.contains(&"collision_integration"));
    assert!(
        collision.args.contains(&"--features") && collision.args.contains(&"physics-2d"),
        "collision_integration must run with physics-2d so the #![cfg]-gated tests execute"
    );
}

#[test]
fn heavy_and_ui_steps_are_process_isolated_with_timeouts() {
    for step in gpu_steps()
        .into_iter()
        .chain(replay_steps())
        .chain(ui_doc_steps())
        .chain(input_steps())
        .chain(viewport_steps())
        .chain(tilemap_steps())
        .chain(ui_linux_steps())
        .chain(ui_mac_steps())
        .chain(dogfood_steps())
        .chain(dogfood_runtime_steps())
        .chain(release_steps())
        .chain(build_matrix_steps())
        .chain(device_smoke_steps())
    {
        assert_eq!(step.program, "cargo");
        assert!(step.timeout >= Duration::from_secs(60), "{}", step.name);
    }
}

#[test]
fn all_tier_deduplicates_shared_steps() {
    let steps = VerifyTier::AllAvailable.steps();
    let session_tests = steps
        .iter()
        .filter(|step| step.name == "editor CLI session tests")
        .count();
    assert_eq!(session_tests, 1);
}

#[test]
fn platform_aggregate_tiers_keep_native_requirements_scoped() {
    let mac = VerifyTier::Mac.steps();
    assert!(mac
        .iter()
        .any(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::MacOs)));
    assert!(!mac
        .iter()
        .any(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::LinuxKde)));

    let linux = VerifyTier::Linux.steps();
    assert!(linux
        .iter()
        .any(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::LinuxKde)));
    assert!(!linux
        .iter()
        .any(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::MacOs)));

    let android = VerifyTier::Android.steps();
    assert_eq!(android, headless_validation_steps());
}

#[test]
fn all_available_reports_unavailable_without_failing() {
    let report = StepReport {
        name: "missing platform".to_string(),
        command: vec!["probe".to_string()],
        duration: Duration::from_millis(1),
        outcome: StepOutcome::Unavailable("not on this host".to_string()),
        stdout_log: None,
        stderr_log: None,
    };
    let available = VerifySummary {
        tier: VerifyTier::AllAvailable,
        duration: Duration::from_millis(1),
        log_dir: PathBuf::from("target/test"),
        reports: vec![report.clone()],
    };
    let strict = VerifySummary {
        tier: VerifyTier::AllStrict,
        duration: Duration::from_millis(1),
        log_dir: PathBuf::from("target/test"),
        reports: vec![report],
    };

    assert!(available.passed());
    assert!(!strict.passed());
}

#[test]
fn every_action_has_non_happy_path_coverage() {
    assert!(
        ACTIONS.len() >= 110,
        "action inventory should stay explicit"
    );
    for spec in ACTIONS {
        assert!(
            spec.cases.iter().any(|case| case.is_non_happy_path()),
            "{} / {} only covers the happy path",
            spec.category,
            spec.action
        );
    }
}

#[test]
fn action_coverage_mapping_is_split_from_action_catalog() {
    let actions_src = include_str!("actions.rs");
    let coverage_map_src = include_str!("actions/coverage_map.rs");

    assert!(
        actions_src.contains("#[path = \"actions/coverage_map.rs\"]\nmod coverage_map;"),
        "actions root must load coverage mapping through a focused submodule"
    );
    assert!(
        actions_src.contains("pub(crate) use coverage_map::action_coverage;"),
        "actions root must preserve the existing action_coverage API"
    );
    for helper in [
        "pub(crate) fn action_coverage(",
        "fn play_action_coverage(",
        "fn viewport_action_coverage(",
        "fn dogfood_runtime_action_coverage(",
    ] {
        assert!(
            !actions_src.contains(helper),
            "actions root must not own coverage helper `{helper}`"
        );
        assert!(
            coverage_map_src.contains(helper),
            "coverage map module must own coverage helper `{helper}`"
        );
    }
    assert!(
        actions_src.contains("pub(crate) const ACTIONS: &[ActionSpec]"),
        "static action catalog remains in the actions root for this focused split"
    );
}

#[test]
fn linux_ui_tier_is_graphical_session_gated() {
    let steps = ui_linux_steps();
    assert_eq!(steps.len(), 3);
    assert!(steps
        .iter()
        .all(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::LinuxKde)));
}

#[test]
fn mac_ui_tier_is_graphical_session_gated() {
    let steps = ui_mac_steps();
    assert_eq!(steps.len(), 4);
    assert!(steps
        .iter()
        .all(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::MacOs)));
    assert!(steps
        .iter()
        .any(|step| step.name == "macOS native editor window automation"));
}

#[test]
fn dogfood_tier_runs_backend_conformance_in_isolation() {
    let steps = dogfood_steps();
    assert_eq!(steps.len(), 1);
    assert!(steps[0].args.contains(&"backend_conformance"));
    assert!(steps[0].args.contains(&"--locked"));
    assert!(steps[0].args.contains(&"--ignored"));
    assert!(steps[0].args.contains(&"--exact"));
    assert!(steps[0].args.contains(&"--test-threads=1"));
    assert!(steps[0].env.contains(&("CARGO_BUILD_JOBS", "2")));
    assert!(steps[0].env.contains(&("RUST_TEST_THREADS", "1")));
    assert!(!steps[0]
        .env
        .iter()
        .any(|(key, _)| *key == "ACACIA_CONFORMANCE_SOAK_SECONDS"));
    assert_eq!(
        steps[0].kind,
        StepKind::HostRequired(HostPlatform::LinuxX86_64)
    );
    let options = VerifyOptions::parse(vec!["dogfood".into(), "--dry-run".into()]).unwrap();
    let plan = verify_plan_json(options.tier, &steps, &options);
    assert_eq!(plan["steps"][0]["requires"], "linux-x86_64");
    assert!(plan["steps"][0]["display"]
        .as_str()
        .unwrap()
        .starts_with("[requires-linux-x86_64] "));
}

#[test]
fn dogfood_runtime_tier_is_process_isolated() {
    let steps = dogfood_runtime_steps();
    assert_eq!(steps.len(), 2);
    assert!(steps[0].args.contains(&"--no-run"));
    assert!(steps[1].args.contains(&"--ignored"));
    assert!(steps[1].args.contains(&"--exact"));
    assert!(steps[1].args.contains(&"--test-threads=1"));
    assert!(steps[1].env.contains(&("RUST_TEST_THREADS", "1")));
    assert!(steps[1]
        .env
        .contains(&("ACACIA_VERIFY_STRICT_CORECLR", "1")));
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"runtime_api_probe")));
}

#[test]
fn release_tier_covers_build_contracts_before_release_builds() {
    let steps = release_steps();
    assert_eq!(steps.len(), 6);
    assert!(steps.iter().any(|step| step.args.contains(&"platform::")));
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"bundle::test_bundle_")));
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"run_streaming_command")));
    assert!(steps.iter().any(|step| step.args
        == vec![
            "build",
            "-p",
            "acacia-cli",
            "--release",
            "--no-default-features"
        ]));
    assert!(steps.iter().any(|step| step.args
        == vec![
            "build",
            "-p",
            "acacia-cli",
            "--release",
            "--no-default-features",
            "--features",
            "full"
        ]));
    assert!(steps
        .iter()
        .any(|step| step.args == vec!["build", "-p", "acacia-editor-shell", "--release"]));
}

#[test]
fn build_matrix_tier_has_no_sample_backed_player_targets() {
    let steps = build_matrix_steps();
    assert!(steps.is_empty());
}

#[test]
fn device_smoke_tier_has_no_sample_backed_launches() {
    let steps = device_smoke_steps();
    assert!(steps.is_empty());
}

#[test]
fn device_smoke_dry_run_reports_device_requirements() {
    let options = VerifyOptions::parse(vec![
        "device-smoke".into(),
        "--dry-run".into(),
        "--json".into(),
    ])
    .unwrap();
    let steps = options.tier.steps();
    let plan = verify_plan_json(options.tier, &steps, &options);

    assert_eq!(plan["tier"], "device-smoke");
    assert_eq!(plan["steps"].as_array().unwrap().len(), 0);
}

#[test]
fn action_case_labels_are_stable() {
    assert_eq!(CaseKind::Failure.label(), "failure");
    assert_eq!(CaseKind::UndoRedo.label(), "undo-redo");
    assert_eq!(CaseKind::Unavailable.label(), "unavailable");
}

#[test]
fn action_coverage_marks_linux_native_gui_work_deferred() {
    let linux = action_coverage(find_action(
        "linux-ui",
        "drive KDE window focus keyboard pointer canvas hit testing and text input",
    ));
    assert_eq!(linux.status, CoverageStatus::Deferred);
    assert!(linux.tiers.contains(&"ui-linux"));
    assert!(linux.detail.contains("real KDE"));
}

#[test]
fn action_coverage_marks_macos_native_preflight_and_readback_as_runnable() {
    let preflight = action_coverage(find_action("mac-ui", "detect logged-in macOS GUI session"));
    assert_eq!(preflight.status, CoverageStatus::Covered);
    assert_eq!(preflight.tiers, TIERS_UI_MAC);

    let native = action_coverage(find_action(
        "mac-ui",
        "assert menu event loop focus keyboard and pointer delivery",
    ));
    assert_eq!(native.status, CoverageStatus::Covered);
    assert_eq!(native.tiers, TIERS_UI_MAC);
    assert!(native.detail.contains("native mouse/key events"));

    let readback = action_coverage(find_action(
        "mac-ui",
        "verify Metal adapter and viewport render readback",
    ));
    assert_eq!(readback.status, CoverageStatus::Covered);
    assert_eq!(readback.tiers, TIERS_UI_MAC);

    let resize = action_coverage(find_action("mac-ui", "verify viewport resize readback"));
    assert_eq!(resize.status, CoverageStatus::Covered);
    assert_eq!(resize.tiers, TIERS_UI_MAC);
}

#[test]
fn action_coverage_marks_runtime_probe_wired_and_removed_samples_deferred() {
    let linux_player = action_coverage(find_action("build", "build Linux player"));
    assert_eq!(linux_player.status, CoverageStatus::Deferred);
    assert_eq!(linux_player.tiers, TIERS_BUILD_MATRIX);

    let runtime_window_mouse = action_coverage(find_action(
        "dogfood-runtime",
        "exercise runtime asset server window keyboard and mouse APIs from scripts",
    ));
    assert_eq!(runtime_window_mouse.status, CoverageStatus::Covered);
    assert_eq!(runtime_window_mouse.tiers, TIERS_DOGFOOD_RUNTIME);

    let dogfood_artifacts = action_coverage(find_action(
        "dogfood",
        "step read save load and build Linux and macOS artifacts",
    ));
    assert_eq!(dogfood_artifacts.status, CoverageStatus::Deferred);
    assert_eq!(dogfood_artifacts.tiers, TIERS_DOGFOOD);

    let ios_sim_smoke = action_coverage(find_action(
        "device-smoke",
        "launch iOS simulator build once",
    ));
    assert_eq!(ios_sim_smoke.status, CoverageStatus::Deferred);
    assert_eq!(ios_sim_smoke.tiers, TIERS_DEVICE_SMOKE);
}

#[test]
fn action_coverage_maps_headless_work_to_runnable_tiers() {
    let project = action_coverage(find_action("project", "create project"));
    assert_eq!(project.status, CoverageStatus::Covered);
    assert!(project.tiers.contains(&"editor"));

    let render = action_coverage(find_action("play", "render frame"));
    assert_eq!(render.status, CoverageStatus::Covered);
    assert_eq!(render.tiers, TIERS_GPU_RUNTIME);

    let tilemap = action_coverage(find_action(
        "tilemap",
        "parse tilemap shaders and reject shader contract drift",
    ));
    assert_eq!(tilemap.status, CoverageStatus::Covered);
    assert_eq!(tilemap.tiers, TIERS_TILEMAP);

    let target_validation =
        action_coverage(find_action("build", "reject invalid target or profile"));
    assert_eq!(target_validation.status, CoverageStatus::Covered);
    assert_eq!(target_validation.tiers, TIERS_RELEASE);
}

#[test]
fn every_action_has_explicit_coverage_and_known_tiers() {
    for spec in ACTIONS {
        let coverage = action_coverage(spec);
        assert_ne!(
            coverage.detail, UNMAPPED_COVERAGE_DETAIL,
            "{} / {} has no explicit coverage mapping",
            spec.category, spec.action
        );
        assert!(
            !coverage.detail.is_empty(),
            "{} / {} has no coverage detail",
            spec.category,
            spec.action
        );
        for tier in coverage.tiers {
            VerifyTier::parse(tier).unwrap_or_else(|err| {
                panic!(
                    "{} / {} references unknown verifier tier {tier}: {err}",
                    spec.category, spec.action
                )
            });
        }
    }
}

#[test]
fn actions_json_includes_coverage_status_and_tiers() {
    let value = actions_json();
    let actions = value["actions"].as_array().unwrap();
    assert_eq!(actions.len(), ACTIONS.len());

    let render = actions
        .iter()
        .find(|item| item["category"] == "play" && item["action"] == "render frame")
        .unwrap();
    assert_eq!(render["coverage"]["status"], "covered");
    assert!(render["coverage"]["tiers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|tier| tier.as_str() == Some("gpu-runtime")));

    let linux_ui = actions
        .iter()
        .find(|item| {
            item["category"] == "linux-ui"
                && item["action"] == "launch editor shell and detect window"
        })
        .unwrap();
    assert_eq!(linux_ui["coverage"]["status"], "deferred");
}

#[test]
fn linux_kde_probe_reports_specific_unavailable_reasons() {
    assert_eq!(
        linux_kde_session_unavailable_from(
            None,
            None,
            Some(OsStr::new("/run/user/1000")),
            Some("KDE"),
            None
        )
        .unwrap(),
        "no DISPLAY or WAYLAND_DISPLAY in this session"
    );
    assert_eq!(
        linux_kde_session_unavailable_from(Some(OsStr::new(":0")), None, None, Some("KDE"), None)
            .unwrap(),
        "no XDG_RUNTIME_DIR for the user session bus"
    );
    assert!(linux_kde_session_unavailable_from(
        Some(OsStr::new(":0")),
        None,
        Some(OsStr::new("/run/user/1000")),
        Some("GNOME"),
        None
    )
    .unwrap()
    .contains("expected KDE"));
    assert!(linux_kde_session_unavailable_from(
        None,
        Some(OsStr::new("wayland-0")),
        Some(OsStr::new("/run/user/1000")),
        Some("KDE"),
        Some("x11")
    )
    .unwrap()
    .contains("expected wayland"));
    assert!(linux_kde_session_unavailable_from(
        None,
        Some(OsStr::new("wayland-0")),
        Some(OsStr::new("/run/user/1000")),
        Some("KDE"),
        Some("wayland")
    )
    .is_none());
    assert!(linux_kde_session_unavailable_from(
        Some(OsStr::new(":0")),
        None,
        Some(OsStr::new("/run/user/1000")),
        Some("KDE"),
        Some("x11")
    )
    .is_none());
}

#[test]
fn macos_probe_reports_specific_unavailable_reasons() {
    assert!(macos_gui_session_unavailable_from(
        Some("127.0.0.1 1 127.0.0.1 2"),
        Some(OsStr::new("/Users/acacia")),
        Some(OsStr::new("/var/folders/t")),
        None
    )
    .unwrap()
    .contains("logged-in macOS GUI session is not visible"));
    assert_eq!(
        macos_gui_session_unavailable_from(
            None,
            None,
            Some(OsStr::new("/var/folders/t")),
            Some(OsStr::new("0x1F5:0x0:0x0"))
        )
        .unwrap(),
        "HOME is not set for the macOS GUI user"
    );
    assert_eq!(
        macos_gui_session_unavailable_from(
            None,
            Some(OsStr::new("/Users/acacia")),
            None,
            Some(OsStr::new("0x1F5:0x0:0x0"))
        )
        .unwrap(),
        "TMPDIR is not set for the macOS GUI user"
    );
    assert!(macos_gui_session_unavailable_from(
        None,
        Some(OsStr::new("/Users/acacia")),
        Some(OsStr::new("/var/folders/t")),
        None
    )
    .unwrap()
    .contains("AppKit"));
    assert!(macos_gui_session_unavailable_from(
        None,
        Some(OsStr::new("/Users/acacia")),
        Some(OsStr::new("/var/folders/t")),
        Some(OsStr::new("0x1F5:0x0:0x0"))
    )
    .is_none());
    assert!(macos_gui_session_unavailable_from(
        Some("127.0.0.1 1 127.0.0.1 2"),
        Some(OsStr::new("/Users/acacia")),
        Some(OsStr::new("/var/folders/t")),
        Some(OsStr::new("0x1F5:0x0:0x0"))
    )
    .is_none());
}

#[test]
fn program_lookup_reports_missing_helpers() {
    let temp = tempfile::tempdir().unwrap();
    let helper = temp.path().join("helper");
    std::fs::write(&helper, "#!/bin/sh\n").unwrap();

    assert!(program_exists_in_path(
        "helper",
        &std::env::join_paths([temp.path()]).unwrap()
    ));
    assert!(!program_exists_in_path(
        "missing",
        &std::env::join_paths([temp.path()]).unwrap()
    ));
    assert_eq!(
        missing_programs_in_path(
            &["helper", "missing"],
            &std::env::join_paths([temp.path()]).unwrap()
        ),
        vec!["missing"]
    );
}

fn find_action(category: &str, action: &str) -> &'static ActionSpec {
    ACTIONS
        .iter()
        .find(|spec| spec.category == category && spec.action == action)
        .unwrap_or_else(|| panic!("missing action {category} / {action}"))
}

#[test]
#[ignore = "requires a live Linux KDE graphical session"]
fn linux_ui_preflight() {
    if let Some(message) = linux_kde_session_unavailable() {
        panic!("{message}");
    }
    for program in [
        "dbus-run-session",
        "gdbus",
        "busctl",
        "spectacle",
        "import",
        "xdotool",
    ] {
        assert!(
            program_exists(program),
            "missing Linux UI validation helper on PATH: {program}"
        );
    }
}

#[test]
#[ignore = "requires a logged-in macOS GUI session"]
fn mac_ui_preflight() {
    if let Some(message) = macos_gui_session_unavailable() {
        panic!("{message}");
    }
    for program in ["open", "osascript", "screencapture"] {
        assert!(
            program_exists(program),
            "missing macOS UI validation helper on PATH: {program}"
        );
    }
}

#[test]
#[ignore = "requires a logged-in macOS GUI session with Accessibility/Input Monitoring permission"]
fn mac_ui_native_editor_smoke() {
    if let Some(message) = macos_gui_session_unavailable() {
        panic!("{message}");
    }
    for program in ["open", "osascript", "screencapture"] {
        assert!(
            program_exists(program),
            "missing macOS UI validation helper on PATH: {program}"
        );
    }

    let root = workspace_root().expect("workspace root");
    let staged_project = tempfile::Builder::new()
        .prefix("acacia-mac-ui-project-")
        .tempdir_in(std::env::temp_dir())
        .expect("create mac UI smoke project staging dir");
    let source_project = root.join("samples/scaffold-project");
    let project = staged_project.path().join("scaffold-project");
    copy_dir_recursive(&source_project, &project)
        .expect("stage scaffold project outside macOS protected user folders");
    let artifact_dir = root
        .join("target/acacia-dev/mac-ui-native-editor-smoke")
        .join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&artifact_dir);
    std::fs::create_dir_all(&artifact_dir).expect("create mac UI smoke artifact dir");
    let socket = PathBuf::from(format!("/tmp/acacia-ui-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&socket);

    build_macos_editor_app(&root);
    let app_dir = root.join("target/dev-app/acacia.app");
    assert!(app_dir.is_dir(), "missing app bundle {}", app_dir.display());
    let mut app = launch_macos_editor_app(&root, &app_dir, &project, &socket, &artifact_dir);

    wait_for_live_editor(&socket, Duration::from_secs(45));
    let (process, window) = wait_for_macos_editor_window(Duration::from_secs(45));
    activate_macos_process(&process);
    assert!(
        window.width >= 640.0 && window.height >= 480.0,
        "native window is too small: {window:?}"
    );

    let menus = macos_menu_bar_items(&process);
    for expected in ["File", "Edit", "Window"] {
        assert!(
            menus.iter().any(|menu| menu == expected),
            "native menu bar missing {expected:?}; saw {menus:?}"
        );
    }

    let screenshot = artifact_dir.join("native-window.png");
    capture_macos_screenshot(&screenshot);
    assert!(
        std::fs::metadata(&screenshot)
            .map(|metadata| metadata.len() > 0)
            .unwrap_or(false),
        "screenshot artifact was not written: {}",
        screenshot.display()
    );

    let accessibility_tree = macos_accessibility_tree(&process);
    assert!(
        !accessibility_tree.trim().is_empty(),
        "accessibility tree dump was empty for process {:?}",
        process
    );
    std::fs::write(
        artifact_dir.join("accessibility-tree.txt"),
        accessibility_tree,
    )
    .expect("write accessibility tree artifact");

    open_and_cancel_macos_file_dialog(&process);

    let selected = live_value(
        &socket,
        serde_json::json!({
            "api": "Acacia.Editor.Dock.SelectPanel",
            "arguments": { "panel": "game-view" }
        }),
    );
    assert_eq!(selected["panel"].as_str(), Some("game-view"));

    let snapshot = live_value(
        &socket,
        serde_json::json!({ "api": "Acacia.Editor.Headless.Snapshot" }),
    );
    let project_path = snapshot["projectPath"].as_str().unwrap_or_default();
    let expected_project = project.canonicalize().unwrap_or_else(|_| project.clone());
    let actual_project = Path::new(project_path)
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from(project_path));
    assert!(
        actual_project == expected_project,
        "native editor opened unexpected project: expected {}, snapshot={snapshot}",
        expected_project.display()
    );

    let build_request = serde_json::json!({ "api": "Acacia.Editor.Build.BuildScripts" });
    let build_response = live_request(&socket, &build_request)
        .unwrap_or_else(|err| panic!("live request failed to send {build_request}: {err}"));
    if !build_response["error"].is_null() {
        let jobs = live_value(
            &socket,
            serde_json::json!({ "api": "Acacia.Editor.Service.Jobs.List" }),
        );
        let console = live_value(
            &socket,
            serde_json::json!({ "api": "Acacia.Editor.Diagnostics.EditorConsole.GetEntries" }),
        );
        panic!(
            "BuildScripts failed before native play validation: request={build_request} \
             response={build_response} snapshot={snapshot} jobs={jobs} console={console}"
        );
    }
    let build = build_response["value"].clone();
    let job_id = build["jobId"]
        .as_u64()
        .unwrap_or_else(|| panic!("BuildScripts did not return a job id: {build}"));
    wait_for_editor_job(&socket, job_id, Duration::from_secs(180));

    let play = live_value(
        &socket,
        serde_json::json!({
            "api": "Acacia.Editor.GameView.Play",
            "arguments": { "action": "enter" }
        }),
    );
    assert_eq!(play["playing"].as_bool(), Some(true), "play state: {play}");
    assert_eq!(play["active"].as_bool(), Some(true), "play state: {play}");

    activate_macos_process(&process);
    let point = window.game_view_stage_point();
    let mut input_guard = MacInputGuard::default();
    macos_mouse_move(point.0, point.1);
    macos_mouse_down(point.0, point.1);
    input_guard.mouse_down = Some(point);
    std::thread::sleep(Duration::from_millis(250));

    let pointer_state = live_value(
        &socket,
        serde_json::json!({ "api": "Acacia.Editor.GameView.InputState" }),
    );
    assert_eq!(
        pointer_state["active"].as_bool(),
        Some(true),
        "input state: {pointer_state}"
    );
    assert_json_array_contains(
        &pointer_state["mouseHeld"],
        "Mouse/LeftButton",
        "native mouse down did not reach Game View input",
    );
    let mouse_position = json_number_pair(&pointer_state["mousePosition"])
        .unwrap_or_else(|| panic!("invalid mouse position: {pointer_state}"));
    assert!(
        mouse_position.0 > 0.0 && mouse_position.1 > 0.0,
        "native pointer produced invalid runtime position: {pointer_state}"
    );

    macos_key_down(MAC_KEY_W);
    input_guard.key_down = Some(MAC_KEY_W);
    std::thread::sleep(Duration::from_millis(250));
    let key_state = live_value(
        &socket,
        serde_json::json!({ "api": "Acacia.Editor.GameView.InputState" }),
    );
    assert_json_array_contains(
        &key_state["keyboardHeld"],
        "Keyboard/W",
        "native key down did not reach Game View input",
    );

    input_guard.release_all();
    let _ = live_value(
        &socket,
        serde_json::json!({
            "api": "Acacia.Editor.GameView.Play",
            "arguments": { "action": "exit" }
        }),
    );

    activate_macos_process(&process);
    macos_key_chord(&[MAC_MOD_COMMAND], MAC_KEY_Q);
    assert!(
        app.wait_for_exit(Duration::from_secs(10)),
        "native Command-Q did not terminate the editor; log: {}",
        app.log_path.display()
    );
}

#[derive(Debug)]
struct MacProcessInfo {
    pid: u64,
}

#[derive(Debug)]
struct MacWindowInfo {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl MacWindowInfo {
    fn game_view_stage_point(&self) -> (f64, f64) {
        (
            self.x + self.width * 0.49,
            self.y + (self.height * 0.32).clamp(180.0, self.height - 160.0),
        )
    }
}

struct MacAppGuard {
    child: Option<std::process::Child>,
    log_path: PathBuf,
    home_path: PathBuf,
}

impl MacAppGuard {
    fn wait_for_exit(&mut self, timeout: Duration) -> bool {
        let Some(child) = self.child.as_mut() else {
            return true;
        };
        match child.wait_timeout(timeout) {
            Ok(Some(_)) => {
                self.child = None;
                true
            }
            Ok(None) | Err(_) => false,
        }
    }
}

impl Drop for MacAppGuard {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            if !matches!(child.try_wait(), Ok(Some(_))) {
                request_macos_editor_quit();
                let _ = child.wait_timeout(Duration::from_secs(2));
            }
            if !matches!(child.try_wait(), Ok(Some(_))) {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        let _ = std::fs::remove_dir_all(&self.home_path);
    }
}

#[derive(Default)]
struct MacInputGuard {
    mouse_down: Option<(f64, f64)>,
    key_down: Option<u16>,
}

impl MacInputGuard {
    fn release_all(&mut self) {
        if let Some(key_code) = self.key_down.take() {
            macos_key_up(key_code);
        }
        if let Some((x, y)) = self.mouse_down.take() {
            macos_mouse_up(x, y);
        }
    }
}

impl Drop for MacInputGuard {
    fn drop(&mut self) {
        self.release_all();
    }
}

const MAC_KEY_W: u16 = 13;
const MAC_KEY_Q: u16 = 12;
const MAC_KEY_ESCAPE: u16 = 53;
const MAC_MOD_COMMAND: u32 = 1 << 20;

fn build_macos_editor_app(root: &Path) {
    let status = Command::new("just")
        .current_dir(root)
        .arg("build-profile-macos")
        .status()
        .expect("start macOS editor app bundler");
    assert!(
        status.success(),
        "just build-profile-macos failed with {status}"
    );
}

fn launch_macos_editor_app(
    root: &Path,
    app_dir: &Path,
    project: &Path,
    socket: &Path,
    artifact_dir: &Path,
) -> MacAppGuard {
    let log_path = artifact_dir.join("acacia-editor-shell.log");
    let log = std::fs::File::create(&log_path).expect("create editor shell log");
    let stderr = log.try_clone().expect("clone editor shell log");
    let home = std::env::temp_dir().join(format!("acacia-ui-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("create isolated mac UI smoke HOME");
    let child = Command::new("open")
        .current_dir(root)
        .arg("-n")
        .arg("-W")
        .arg(app_dir)
        .env("HOME", &home)
        .env("ACACIA_EDITOR_PROJECT", project)
        .env("ACACIA_EDITOR_SHELL_SERVE", socket)
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(stderr))
        .spawn()
        .expect("launch bundled macOS editor app");
    MacAppGuard {
        child: Some(child),
        log_path,
        home_path: home,
    }
}

fn copy_dir_recursive(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(destination)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            copy_dir_recursive(&source_path, &destination_path)?;
        } else if file_type.is_file() {
            std::fs::copy(&source_path, &destination_path)?;
        }
    }
    Ok(())
}

fn wait_for_live_editor(socket: &Path, timeout: Duration) {
    let started = Instant::now();
    while started.elapsed() < timeout {
        if socket.exists() {
            if let Ok(value) = live_request(
                socket,
                &serde_json::json!({ "api": "Acacia.Editor.Headless.DescribeRoutes" }),
            ) {
                if value["error"].is_null() {
                    return;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    panic!(
        "live editor socket did not become ready: {}",
        socket.display()
    );
}

fn live_value(socket: &Path, request: serde_json::Value) -> serde_json::Value {
    let response = live_request(socket, &request)
        .unwrap_or_else(|err| panic!("live request failed to send {request}: {err}"));
    assert!(
        response["error"].is_null(),
        "live request returned error for {request}: {response}"
    );
    response["value"].clone()
}

fn live_request(socket: &Path, request: &serde_json::Value) -> Result<serde_json::Value, String> {
    use std::io::{BufRead, Write};
    use std::os::unix::net::UnixStream;

    let mut stream = UnixStream::connect(socket).map_err(|err| format!("connect socket: {err}"))?;
    let line = serde_json::to_string(request).map_err(|err| format!("encode request: {err}"))?;
    stream
        .write_all(line.as_bytes())
        .and_then(|_| stream.write_all(b"\n"))
        .and_then(|_| stream.flush())
        .map_err(|err| format!("write request: {err}"))?;
    let mut reader = std::io::BufReader::new(stream);
    let mut response = String::new();
    reader
        .read_line(&mut response)
        .map_err(|err| format!("read response: {err}"))?;
    serde_json::from_str(response.trim()).map_err(|err| format!("parse response: {err}"))
}

fn wait_for_editor_job(socket: &Path, job_id: u64, timeout: Duration) {
    let started = Instant::now();
    while started.elapsed() < timeout {
        let jobs = live_value(
            socket,
            serde_json::json!({ "api": "Acacia.Editor.Service.Jobs.List" }),
        );
        let Some(job) = jobs
            .as_array()
            .and_then(|jobs| jobs.iter().find(|job| job["id"].as_u64() == Some(job_id)))
        else {
            std::thread::sleep(Duration::from_millis(250));
            continue;
        };
        match job["status"].as_str() {
            Some("Succeeded") => return,
            Some("Failed") | Some("Cancelled") => {
                panic!("editor job {job_id} did not succeed: {job}")
            }
            _ => std::thread::sleep(Duration::from_millis(250)),
        }
    }
    panic!("timed out waiting for editor job {job_id}");
}

fn wait_for_macos_editor_window(timeout: Duration) -> (MacProcessInfo, MacWindowInfo) {
    let started = Instant::now();
    while started.elapsed() < timeout {
        for process in macos_acacia_processes() {
            if let Ok(info) = macos_window_info(&process) {
                return (process, info);
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    panic!(
        "macOS editor process did not expose a native window; candidates:\n{}",
        macos_acacia_process_diagnostics()
    );
}

fn macos_acacia_processes() -> Vec<MacProcessInfo> {
    let script = r#"
tell application "System Events"
set outputRows to {}
repeat with proc in processes
    set procName to name of proc as text
    if procName contains "acacia" or procName contains "Acacia" then set end of outputRows to procName & "," & (unix id of proc as text)
end repeat
set AppleScript's text item delimiters to linefeed
return outputRows as text
end tell
"#;
    osascript(script)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let (_, pid) = line.trim().rsplit_once(',')?;
            Some(MacProcessInfo {
                pid: pid.trim().parse().ok()?,
            })
        })
        .collect()
}

fn macos_acacia_process_diagnostics() -> String {
    let script = r#"
tell application "System Events"
set outputRows to {}
repeat with proc in processes
    set procName to name of proc as text
    if procName contains "acacia" or procName contains "Acacia" then
        set windowCount to 0
        try
            set windowCount to count of windows of proc
        end try
        set end of outputRows to procName & "," & (unix id of proc as text) & ",windows=" & (windowCount as text)
    end if
end repeat
set AppleScript's text item delimiters to linefeed
return outputRows as text
end tell
"#;
    osascript(script).unwrap_or_else(|err| format!("diagnostics failed: {err}"))
}

fn macos_window_info(process: &MacProcessInfo) -> Result<MacWindowInfo, String> {
    let process = applescript_process_selector(process);
    let script = format!(
        r#"
tell application "System Events"
tell {process}
    if (count of windows) = 0 then error "no windows"
    tell window 1
        set p to position
        set s to size
        set t to name
        return (item 1 of p as text) & "," & (item 2 of p as text) & "," & (item 1 of s as text) & "," & (item 2 of s as text) & "," & t
    end tell
end tell
end tell
"#
    );
    let output = osascript(&script)?;
    let parts = output.trim().splitn(5, ',').collect::<Vec<_>>();
    if parts.len() != 5 {
        return Err(format!("unexpected window info: {output}"));
    }
    Ok(MacWindowInfo {
        x: parts[0]
            .parse::<f64>()
            .map_err(|err| format!("parse window x: {err}"))?,
        y: parts[1]
            .parse::<f64>()
            .map_err(|err| format!("parse window y: {err}"))?,
        width: parts[2]
            .parse::<f64>()
            .map_err(|err| format!("parse window width: {err}"))?,
        height: parts[3]
            .parse::<f64>()
            .map_err(|err| format!("parse window height: {err}"))?,
    })
}

fn activate_macos_process(process: &MacProcessInfo) {
    let process = applescript_process_selector(process);
    let script = format!(
        r#"
tell application "System Events"
tell {process}
    set frontmost to true
    if (count of windows) > 0 then perform action "AXRaise" of window 1
end tell
end tell
"#
    );
    osascript(&script).expect("activate macOS editor process");
    std::thread::sleep(Duration::from_millis(250));
}

fn request_macos_editor_quit() {
    let Some(process_info) = macos_acacia_processes().into_iter().next() else {
        return;
    };
    let process = applescript_process_selector(&process_info);
    let script = format!(
        r#"
tell application "System Events"
tell {process}
    set frontmost to true
end tell
keystroke "q" using command down
end tell
"#
    );
    let _ = osascript(&script);
}

fn macos_menu_bar_items(process: &MacProcessInfo) -> Vec<String> {
    let process = applescript_process_selector(process);
    let script = format!(
        r#"
tell application "System Events"
tell {process}
    set outputRows to name of every menu bar item of menu bar 1
    set AppleScript's text item delimiters to linefeed
    return outputRows as text
end tell
end tell
"#
    );
    osascript(&script)
        .expect("read macOS menu bar items")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

fn capture_macos_screenshot(path: &Path) {
    let status = Command::new("screencapture")
        .arg("-x")
        .arg(path)
        .status()
        .expect("run screencapture");
    assert!(status.success(), "screencapture failed with {status}");
}

fn macos_accessibility_tree(process: &MacProcessInfo) -> String {
    let process = applescript_process_selector(process);
    let script = format!(
        r#"
tell application "System Events"
tell {process}
    if (count of windows) = 0 then error "no windows"
    set outputRows to {{}}
    set elements to entire contents of window 1
    repeat with elementRef in elements
        set roleText to ""
        set nameText to ""
        try
            set roleText to role of elementRef as text
        end try
        try
            set nameText to name of elementRef as text
        end try
        set end of outputRows to roleText & " " & nameText
        if (count of outputRows) > 500 then exit repeat
    end repeat
    set AppleScript's text item delimiters to linefeed
    return outputRows as text
end tell
end tell
"#
    );
    osascript(&script).expect("dump macOS accessibility tree")
}

fn open_and_cancel_macos_file_dialog(process: &MacProcessInfo) {
    activate_macos_process(process);
    let before = macos_dialog_counts(process);
    let process_selector = applescript_process_selector(process);
    let script = format!(
        r#"
tell application "System Events"
tell {process_selector}
    click menu bar item "File" of menu bar 1
    tell menu "File" of menu bar item "File" of menu bar 1
        repeat with itemRef in menu items
            if (name of itemRef as text) begins with "Open World" then
                click itemRef
                return "clicked"
            end if
        end repeat
    end tell
end tell
end tell
error "Open World menu item not found"
"#
    );
    osascript(&script).expect("open native macOS file dialog from menu");
    wait_for_macos_dialog_change(process, before, Duration::from_secs(10));
    macos_key_chord(&[], MAC_KEY_ESCAPE);
    wait_for_macos_dialog_settled(process, before, Duration::from_secs(10));
}

fn macos_dialog_counts(process: &MacProcessInfo) -> (u64, u64) {
    let process = applescript_process_selector(process);
    let script = format!(
        r#"
tell application "System Events"
tell {process}
    set windowCount to count of windows
    set sheetCount to 0
    repeat with win in windows
        set sheetCount to sheetCount + (count of sheets of win)
    end repeat
    return (windowCount as text) & "," & (sheetCount as text)
end tell
end tell
"#
    );
    let output = osascript(&script).expect("read macOS dialog counts");
    parse_count_pair(output.trim()).expect("parse macOS dialog counts")
}

fn wait_for_macos_dialog_change(process: &MacProcessInfo, before: (u64, u64), timeout: Duration) {
    let started = Instant::now();
    while started.elapsed() < timeout {
        let now = macos_dialog_counts(process);
        if now.0 > before.0 || now.1 > before.1 {
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    panic!("native file dialog did not appear for process {process:?}");
}

fn wait_for_macos_dialog_settled(process: &MacProcessInfo, before: (u64, u64), timeout: Duration) {
    let started = Instant::now();
    while started.elapsed() < timeout {
        let now = macos_dialog_counts(process);
        if now.0 <= before.0 && now.1 <= before.1 {
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    panic!("native file dialog did not dismiss for process {process:?}");
}

fn parse_count_pair(value: &str) -> Option<(u64, u64)> {
    let (first, second) = value.split_once(',')?;
    Some((first.trim().parse().ok()?, second.trim().parse().ok()?))
}

fn assert_json_array_contains(value: &serde_json::Value, expected: &str, message: &str) {
    let contains = value
        .as_array()
        .map(|items| items.iter().any(|item| item.as_str() == Some(expected)))
        .unwrap_or(false);
    assert!(contains, "{message}: {value}");
}

fn json_number_pair(value: &serde_json::Value) -> Option<(f64, f64)> {
    let values = value.as_array()?;
    Some((values.first()?.as_f64()?, values.get(1)?.as_f64()?))
}

fn applescript_process_selector(process: &MacProcessInfo) -> String {
    format!("(first process whose unix id is {})", process.pid)
}

fn osascript(script: &str) -> Result<String, String> {
    let mut command = Command::new("osascript");
    for line in script.lines().filter(|line| !line.trim().is_empty()) {
        command.arg("-e").arg(line);
    }
    let output = command
        .output()
        .map_err(|err| format!("start osascript: {err}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err(format!(
            "osascript failed with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Clone, Copy)]
struct MacPoint {
    x: f64,
    y: f64,
}

#[cfg(target_os = "macos")]
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CGEventCreateMouseEvent(
        source: *mut std::ffi::c_void,
        mouse_type: u32,
        mouse_cursor_position: MacPoint,
        mouse_button: u32,
    ) -> *mut std::ffi::c_void;
    fn CGEventCreateKeyboardEvent(
        source: *mut std::ffi::c_void,
        virtual_key: u16,
        key_down: bool,
    ) -> *mut std::ffi::c_void;
    fn CGEventSetFlags(event: *mut std::ffi::c_void, flags: u64);
    fn CGEventPost(tap: u32, event: *mut std::ffi::c_void);
    fn CFRelease(cf: *const std::ffi::c_void);
}

#[cfg(target_os = "macos")]
const MAC_EVENT_TAP_HID: u32 = 0;
const MAC_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
const MAC_EVENT_LEFT_MOUSE_UP: u32 = 2;
const MAC_EVENT_MOUSE_MOVED: u32 = 5;
#[cfg(target_os = "macos")]
const MAC_MOUSE_BUTTON_LEFT: u32 = 0;

#[cfg(target_os = "macos")]
fn post_macos_mouse_event(kind: u32, x: f64, y: f64) {
    unsafe {
        let event = CGEventCreateMouseEvent(
            std::ptr::null_mut(),
            kind,
            MacPoint { x, y },
            MAC_MOUSE_BUTTON_LEFT,
        );
        assert!(!event.is_null(), "CGEventCreateMouseEvent returned null");
        CGEventPost(MAC_EVENT_TAP_HID, event);
        CFRelease(event);
    }
}

#[cfg(not(target_os = "macos"))]
fn post_macos_mouse_event(_kind: u32, _x: f64, _y: f64) {
    panic!("macOS mouse events are unavailable on this platform");
}

#[cfg(target_os = "macos")]
fn post_macos_key_event(key_code: u16, down: bool, flags: u32) {
    unsafe {
        let event = CGEventCreateKeyboardEvent(std::ptr::null_mut(), key_code, down);
        assert!(!event.is_null(), "CGEventCreateKeyboardEvent returned null");
        CGEventSetFlags(event, u64::from(flags));
        CGEventPost(MAC_EVENT_TAP_HID, event);
        CFRelease(event);
    }
}

#[cfg(not(target_os = "macos"))]
fn post_macos_key_event(_key_code: u16, _down: bool, _flags: u32) {
    panic!("macOS key events are unavailable on this platform");
}

fn macos_mouse_move(x: f64, y: f64) {
    post_macos_mouse_event(MAC_EVENT_MOUSE_MOVED, x, y);
}

fn macos_mouse_down(x: f64, y: f64) {
    post_macos_mouse_event(MAC_EVENT_LEFT_MOUSE_DOWN, x, y);
}

fn macos_mouse_up(x: f64, y: f64) {
    post_macos_mouse_event(MAC_EVENT_LEFT_MOUSE_UP, x, y);
}

fn macos_key_down(key_code: u16) {
    post_macos_key_event(key_code, true, 0);
}

fn macos_key_up(key_code: u16) {
    post_macos_key_event(key_code, false, 0);
}

fn macos_key_chord(modifiers: &[u32], key_code: u16) {
    let flags = modifiers.iter().fold(0, |flags, modifier| flags | modifier);
    post_macos_key_event(key_code, true, flags);
    std::thread::sleep(Duration::from_millis(80));
    post_macos_key_event(key_code, false, flags);
}

fn program_exists(program: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    program_exists_in_path(program, &path)
}

fn missing_programs_in_path<'a>(programs: &'a [&'a str], path: &OsStr) -> Vec<&'a str> {
    programs
        .iter()
        .copied()
        .filter(|program| !program_exists_in_path(program, path))
        .collect()
}

fn program_exists_in_path(program: &str, path: &OsStr) -> bool {
    std::env::split_paths(path).any(|dir| dir.join(program).is_file())
}
