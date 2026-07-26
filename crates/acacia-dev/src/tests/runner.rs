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
fn rejects_command_alias_flags() {
    for flag in ["--list", "--dry-run", "--tiers", "--actions"] {
        assert!(VerifyOptions::parse(vec![flag.into()]).is_err(), "{flag}");
        assert!(
            VerifyOptions::parse_plan(vec![flag.into()]).is_err(),
            "{flag}"
        );
    }
    assert!(VerifyOptions::parse(vec!["help".into()]).is_err());
    assert!(VerifyOptions::parse_plan(vec!["help".into()]).is_err());
}

#[test]
fn plan_rejects_check_only_options() {
    assert!(VerifyOptions::parse_plan(vec!["--keep-going".into()]).is_err());
    assert!(VerifyOptions::parse_plan(vec!["--all".into()]).is_err());
    assert!(VerifyOptions::parse_plan(vec!["--no-cache".into()]).is_err());
    assert!(VerifyOptions::parse_plan(vec!["--no-prewarm".into()]).is_err());
    assert!(VerifyOptions::parse_plan(vec!["--log-dir=target/logs".into()]).is_err());
    assert!(VerifyOptions::parse_plan(vec!["--only=rustfmt".into()]).is_ok());
}

#[test]
fn verify_options_accept_the_just_argument_separator() {
    let options =
        VerifyOptions::parse(vec!["mac".into(), "--".into(), "--keep-going".into()]).unwrap();

    assert_eq!(options.tier, VerifyTier::Mac);
    assert!(options.keep_going);
}

#[test]
fn verify_options_reject_multiple_tiers() {
    let error = VerifyOptions::parse(vec!["fast".into(), "gpu".into()]).unwrap_err();

    assert!(error.contains("at most one tier"));
}

#[test]
fn compact_tier_catalog_lists_metadata_without_expanding_steps() {
    let catalog = format_tier_catalog();

    assert_eq!(catalog.lines().count(), 27);
    assert!(catalog.contains("fast"));
    assert!(catalog.contains("Baseline formatting, lint, unit, and binding checks"));
    assert!(catalog.contains("all-strict"));
    assert!(!catalog.contains("build-matrix"));
    assert!(!catalog.contains("device-smoke"));
    assert!(!catalog.contains("verify-"));
    assert!(!catalog.contains("timeout="));
    assert!(!catalog.contains("rustfmt check"));
}

#[test]
fn compact_command_help_matches_each_parser() {
    let check_help = format_check_help();
    let plan_help = format_plan_help();

    assert!(check_help.contains("just check [tier]"));
    assert!(check_help.contains("--keep-going"));
    assert!(check_help.contains("--all"));
    assert!(check_help.contains("--no-cache"));
    assert!(check_help.contains("--no-prewarm"));
    assert!(check_help.contains("--log-dir"));
    assert!(plan_help.contains("just plan [tier]"));
    assert!(!plan_help.contains("--keep-going"));
    assert!(!plan_help.contains("--all"));
    assert!(!plan_help.contains("--no-cache"));
    assert!(!plan_help.contains("--no-prewarm"));
    assert!(!plan_help.contains("--log-dir"));
    assert!(check_help.contains("Default tier: fast"));
    assert!(plan_help.contains("Default tier: fast"));
    assert!(!check_help.contains("verify-fast"));
    assert!(!plan_help.contains("verify-fast"));
    assert!(check_help.lines().count() < 50);
    assert!(plan_help.lines().count() < 50);
}

#[test]
fn compact_normal_run_omits_the_expanded_plan() {
    let options = VerifyOptions::parse(vec!["fast".into()]).unwrap();
    let steps = vec![Step::command("focused check", "cargo", vec!["check"])];

    assert!(format_plan_if_requested(options.tier, &steps, &options).is_none());

    let plan_options = VerifyOptions::parse_plan(vec!["fast".into()]).unwrap();
    let plan = format_plan_if_requested(plan_options.tier, &steps, &plan_options).unwrap();
    assert!(plan.starts_with("fast (1 step):"));
    assert!(plan.contains("focused check"));
}

#[test]
fn compact_passed_step_status_is_one_line_and_omits_log_paths() {
    let report = StepReport {
        name: "focused check".to_string(),
        command: vec!["cargo".to_string(), "check".to_string()],
        duration: Duration::from_millis(12),
        outcome: StepOutcome::Passed,
        stdout_log: Some(PathBuf::from("target/logs/stdout.log")),
        stderr_log: Some(PathBuf::from("target/logs/stderr.log")),
    };

    let output = format_step_report(&report, 2, 7);

    assert_eq!(output.lines().count(), 1);
    assert!(output.starts_with("[2/7] passed focused check"));
    assert!(!output.contains("stdout.log"));
    assert!(!output.contains("stderr.log"));
}

#[test]
fn compact_cached_step_status_is_one_line_without_duration_or_logs() {
    let report = StepReport {
        name: "focused check".to_string(),
        command: vec!["cargo".to_string(), "check".to_string()],
        duration: Duration::ZERO,
        outcome: StepOutcome::Cached,
        stdout_log: Some(PathBuf::from("target/logs/stdout.log")),
        stderr_log: Some(PathBuf::from("target/logs/stderr.log")),
    };

    let output = format_step_report(&report, 2, 7);

    assert_eq!(output.lines().count(), 1);
    assert_eq!(output, "[2/7] cached focused check\n");
    assert!(!output.contains('('));
    assert!(!output.contains("stdout.log"));
    assert!(!output.contains("stderr.log"));
}

#[test]
fn compact_failed_step_status_includes_its_log_paths() {
    let report = StepReport {
        name: "focused check".to_string(),
        command: vec!["cargo".to_string(), "check".to_string()],
        duration: Duration::from_millis(12),
        outcome: StepOutcome::Failed("exit status 7".to_string()),
        stdout_log: Some(PathBuf::from("target/logs/stdout.log")),
        stderr_log: Some(PathBuf::from("target/logs/stderr.log")),
    };

    let output = format_step_report(&report, 2, 7);

    assert_eq!(output.lines().count(), 3);
    assert!(output.starts_with("[2/7] failed focused check"));
    assert!(output.contains("exit status 7"));
    assert!(output.contains("stdout: target/logs/stdout.log"));
    assert!(output.contains("stderr: target/logs/stderr.log"));
}

#[test]
fn compact_successful_summary_prints_only_the_final_log_directory() {
    let summary = VerifySummary {
        tier: VerifyTier::Fast,
        duration: Duration::from_secs(2),
        log_dir: PathBuf::from("target/logs"),
        reports: vec![StepReport {
            name: "focused check".to_string(),
            command: vec!["cargo".to_string(), "check".to_string()],
            duration: Duration::from_secs(1),
            outcome: StepOutcome::Passed,
            stdout_log: Some(PathBuf::from("target/logs/stdout.log")),
            stderr_log: Some(PathBuf::from("target/logs/stderr.log")),
        }],
    };

    let output = format_summary(&summary);

    assert_eq!(output.matches("target/logs").count(), 1);
    assert!(output.starts_with("check fast passed"));
    assert!(output.ends_with("logs: target/logs\n"));
    assert!(!output.contains("focused check"));
    assert!(!output.contains("stdout.log"));
    assert!(!output.contains("summary:"));
}

#[test]
fn summary_states_the_cached_count_only_when_steps_were_reused() {
    let cached = |name: &str| StepReport {
        name: name.to_string(),
        command: vec!["cargo".to_string(), "check".to_string()],
        duration: Duration::ZERO,
        outcome: StepOutcome::Cached,
        stdout_log: None,
        stderr_log: None,
    };
    let executed = StepReport {
        name: "fresh check".to_string(),
        command: vec!["cargo".to_string(), "check".to_string()],
        duration: Duration::from_millis(12),
        outcome: StepOutcome::Passed,
        stdout_log: None,
        stderr_log: None,
    };
    let summarize = |reports: Vec<StepReport>| VerifySummary {
        tier: VerifyTier::Fast,
        duration: Duration::from_secs(2),
        log_dir: PathBuf::from("target/logs"),
        reports,
    };

    let reused = summarize(vec![cached("first"), cached("second"), executed.clone()]);
    let output = format_summary(&reused);
    assert!(
        output.contains(
            "2 of 3 steps cached (inputs unchanged since their last pass); use --all to re-run everything\n"
        ),
        "unexpected summary: {output}"
    );
    assert!(output.starts_with("check fast passed"));
    assert!(output.ends_with("logs: target/logs\n"));
    assert_eq!(reused.to_json()["cachedSteps"], 2);

    let single = summarize(vec![cached("only")]);
    assert!(format_summary(&single).contains("1 of 1 step cached ("));

    let executed_only = summarize(vec![executed]);
    let output = format_summary(&executed_only);
    assert!(!output.contains("cached"), "unexpected summary: {output}");
    assert_eq!(executed_only.to_json()["cachedSteps"], 0);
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
    let options =
        VerifyOptions::parse_plan(vec!["gpu".into(), "--json".into(), "--timeout=12".into()])
            .unwrap();
    let steps = filter_steps(options.tier.steps(), &["readback".into()], &[]).unwrap();
    let plan = verify_plan_json(options.tier, &steps, &options);

    assert_eq!(plan["tier"], "gpu");
    assert_eq!(plan["mode"], "plan");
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
fn workspace_environment_paths_are_resolved_absolutely() {
    let temp = tempfile::tempdir().unwrap();
    let artifact = temp.path().join("target/fixture-worker");
    std::fs::create_dir_all(artifact.parent().unwrap()).unwrap();
    std::fs::write(&artifact, b"worker").unwrap();
    let step = Step::command(
        "absolute worker environment",
        "sh",
        vec!["-c", "printf %s \"$WORKER\""],
    )
    .with_workspace_env("WORKER", "target/fixture-worker")
    .requiring_workspace_artifact("target/fixture-worker");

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
    let resolved = std::fs::read_to_string(report.stdout_log.unwrap()).unwrap();
    assert!(std::path::Path::new(&resolved).is_absolute());
    assert_eq!(std::path::Path::new(&resolved), artifact);
    assert!(report
        .command
        .contains(&"WORKER=<workspace>/target/fixture-worker".to_string()));
}

#[test]
fn successful_process_without_declared_artifact_fails() {
    let temp = tempfile::tempdir().unwrap();
    let step = Step::command("missing artifact", "true", vec![])
        .producing_workspace_artifact("target/missing");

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

    let StepOutcome::Failed(message) = report.outcome else {
        panic!("missing output must fail");
    };
    assert!(message.contains("declared artifact was not produced"));
    assert!(message.contains(&temp.path().join("target/missing").display().to_string()));
}

#[test]
fn stale_preexisting_artifact_does_not_satisfy_a_noop_producer() {
    let temp = tempfile::tempdir().unwrap();
    let artifact = temp.path().join("target/stale");
    std::fs::create_dir_all(artifact.parent().unwrap()).unwrap();
    std::fs::write(&artifact, b"old").unwrap();
    let step =
        Step::command("noop producer", "true", vec![]).producing_workspace_artifact("target/stale");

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

    assert!(matches!(report.outcome, StepOutcome::Failed(_)));
    assert!(!artifact.exists(), "the stale artifact must be removed");
}

#[cfg(unix)]
#[test]
fn declared_executable_must_be_nonempty_and_executable() {
    let temp = tempfile::tempdir().unwrap();
    let empty = Step::command(
        "empty executable",
        "sh",
        vec!["-c", "mkdir -p target; : > target/worker"],
    )
    .producing_workspace_executable("target/worker");
    let report = empty
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();
    let StepOutcome::Failed(message) = report.outcome else {
        panic!("an empty executable artifact must fail");
    };
    assert!(message.contains("is empty"), "{message}");

    let not_executable = Step::command(
        "non-executable file",
        "sh",
        vec!["-c", "printf worker > target/worker"],
    )
    .producing_workspace_executable("target/worker");
    let report = not_executable
        .run(
            temp.path(),
            &StepRunConfig {
                index: 1,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();
    let StepOutcome::Failed(message) = report.outcome else {
        panic!("a non-executable artifact must fail");
    };
    assert!(message.contains("is not executable"), "{message}");
}

#[cfg(unix)]
#[test]
fn executable_requirement_accepts_only_a_valid_worker() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let artifact = temp.path().join("target/worker");
    std::fs::create_dir_all(artifact.parent().unwrap()).unwrap();
    std::fs::write(&artifact, b"worker").unwrap();
    std::fs::set_permissions(&artifact, std::fs::Permissions::from_mode(0o755)).unwrap();
    let step = Step::command("valid executable", "true", vec![])
        .requiring_workspace_executable("target/worker");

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
}

#[test]
fn missing_required_artifact_fails_before_starting_the_process() {
    let temp = tempfile::tempdir().unwrap();
    let step = Step::command("requires worker", "false", vec![])
        .requiring_workspace_artifact("target/missing");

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

    let StepOutcome::Failed(message) = report.outcome else {
        panic!("missing requirement must fail");
    };
    assert!(message.contains("required artifact is invalid"));
    assert!(message.contains(&temp.path().join("target/missing").display().to_string()));
}

#[test]
fn workspace_artifact_paths_cannot_escape_the_workspace() {
    let temp = tempfile::tempdir().unwrap();
    let step =
        Step::command("escaping artifact", "true", vec![]).requiring_workspace_artifact("../tool");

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

    let StepOutcome::Failed(message) = report.outcome else {
        panic!("escaping artifact path must fail");
    };
    assert!(
        message.contains("must stay beneath the workspace"),
        "{message}"
    );
}

#[test]
fn workspace_environment_paths_cannot_escape_the_workspace() {
    let temp = tempfile::tempdir().unwrap();
    let step = Step::command("escaping environment", "true", vec![])
        .with_workspace_env("WORKER", "../worker");

    let error = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap_err();

    assert!(error.contains("must stay beneath the workspace"), "{error}");
}

#[cfg(unix)]
#[test]
fn workspace_artifact_paths_cannot_escape_through_symlinks() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    symlink(outside.path(), temp.path().join("linked")).unwrap();
    let step =
        Step::command("symlink escape", "true", vec![]).requiring_workspace_artifact("linked/tool");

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

    let StepOutcome::Failed(message) = report.outcome else {
        panic!("symlink escape must fail");
    };
    assert!(message.contains("escapes through a symlink"), "{message}");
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
    assert_eq!(gpu_readback_steps().len(), 2);
    assert_eq!(gpu_shell_steps().len(), 1);

    let combined = gpu_steps();
    assert_eq!(combined.len(), 4);
    let data_path = gpu_readback_steps()
        .into_iter()
        .find(|step| step.name == "GPU ordered compute-copy-readback contract")
        .expect("GPU readback tier must exercise the ordered data path");
    assert!(data_path.args.contains(&"--ignored"));
    assert!(data_path.args.contains(&"--exact"));
    assert!(data_path.args.contains(&"--test-threads=1"));
    assert!(data_path.no_cache);
    assert_eq!(VerifyTier::GpuRuntime.steps(), gpu_runtime_steps());
    assert_eq!(VerifyTier::GpuReadback.steps(), gpu_readback_steps());
    assert_eq!(VerifyTier::GpuShell.steps(), gpu_shell_steps());
}
