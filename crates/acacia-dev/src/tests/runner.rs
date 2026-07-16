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
