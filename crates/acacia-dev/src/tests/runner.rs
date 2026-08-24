#[test]
fn parses_actions_options() {
    let options = ActionOptions::parse(vec!["--coverage".into(), "--json".into()]).unwrap();
    assert!(options.coverage);
    assert!(options.json);

    let help = ActionOptions::parse(vec!["help".into()]).unwrap();
    assert!(help.help);

    let error = ActionOptions::parse(vec!["--bad".into()]).unwrap_err();
    assert_eq!(error, "actions: unexpected argument '--bad' found");
    assert!(!error.contains("Usage:"));
    assert!(ActionOptions::parse(vec!["--help".into(), "--bad".into()]).is_err());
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
    for option in [
        "--keep-going",
        "--all",
        "--no-cache",
        "--no-prewarm",
        "--log-dir=target/logs",
    ] {
        assert_eq!(
            VerifyOptions::parse_plan(vec![option.into()]).unwrap_err(),
            format!("unknown plan option '{option}'")
        );
    }
    assert!(VerifyOptions::parse_plan(vec!["--only=rustfmt".into()]).is_ok());
    assert_eq!(
        VerifyOptions::parse_plan(vec!["--jobs=2".into()])
            .unwrap()
            .jobs
            .unwrap()
            .get(),
        2
    );
    assert_eq!(
        VerifyOptions::parse_plan(vec!["--only".into(), "--keep-going".into()])
            .unwrap()
            .only,
        ["--keep-going"]
    );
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

    assert_eq!(error, "check accepts at most one tier; unexpected 'gpu'");
    assert_eq!(
        VerifyOptions::parse_plan(vec!["fast".into(), "gpu".into()]).unwrap_err(),
        "plan accepts at most one tier; unexpected 'gpu'"
    );
}

#[test]
fn compact_tier_catalog_lists_metadata_without_expanding_steps() {
    let catalog = format_tier_catalog();

    assert_eq!(catalog.lines().count(), 27);
    assert!(catalog.contains("fast"));
    assert!(catalog.contains("gpu-software"));
    assert!(catalog.contains("windows"));
    assert!(catalog.contains("Windows platform aggregate driven through a configured target-device runner"));
    assert!(catalog.contains("Baseline formatting, lint, unit, and binding checks"));
    assert!(!catalog.contains("all-strict"));
    assert!(!catalog.contains("android"));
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
    assert!(check_help.contains("--jobs"));
    assert!(!check_help.contains("record"));
    assert!(check_help.contains("--log-dir"));
    assert!(plan_help.contains("just plan [tier]"));
    assert!(!plan_help.contains("--keep-going"));
    assert!(!plan_help.contains("--all"));
    assert!(!plan_help.contains("--no-cache"));
    assert!(!plan_help.contains("--no-prewarm"));
    assert!(plan_help.contains("--jobs"));
    assert!(!plan_help.contains("record"));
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
    let steps = vec![test_step("focused check", "cargo", vec!["check"])];

    assert!(format_plan_if_requested(options.tier, &steps, &options).is_none());

    let plan_options = VerifyOptions::parse_plan(vec!["fast".into()]).unwrap();
    let plan = format_plan_if_requested(plan_options.tier, &steps, &plan_options).unwrap();
    assert!(plan.starts_with("fast (1 step):"));
    assert!(plan.contains("focused check"));
}

#[test]
fn qualified_acceptance_red_does_not_hide_later_partitions() {
    let step = Step::command(
        "acceptance.fixture-red",
        "qualified acceptance red",
        "cargo",
        vec!["test", "-p", "acacia-acceptance", "--test", "acceptance"],
    )
    .with_evidence(EvidencePolicy::acceptance_artifact(
        "acceptance.ndjson",
        AcceptancePartition::Headless,
    ))
    .producing_workspace_evidence("acceptance.ndjson");
    let report = StepReport {
        id: step.id.as_str().to_owned(),
        name: step.name.to_owned(),
        command: step.command_words(),
        evidence_policy: step.evidence_policy.descriptor(),
        optional_capability: false,
        evidence: Some("canonical red document qualified".to_owned()),
        duration: Duration::ZERO,
        outcome: StepOutcome::Failed("product observations differ".to_owned()),
        stdout_log: None,
        stderr_log: None,
    };
    assert!(!should_stop_after_step(
        &step,
        &report,
        VerifyTier::Acceptance,
        false
    ));

    let mut infrastructure_failure = report.clone();
    infrastructure_failure.evidence = None;
    assert!(should_stop_after_step(
        &step,
        &infrastructure_failure,
        VerifyTier::Acceptance,
        false
    ));

    let ordinary = test_step("ordinary red", "false", vec![]);
    assert!(should_stop_after_step(
        &ordinary,
        &report,
        VerifyTier::Acceptance,
        false
    ));
    assert!(!should_stop_after_step(
        &ordinary,
        &report,
        VerifyTier::Acceptance,
        true
    ));
}

#[test]
fn compact_passed_step_status_is_one_line_and_omits_log_paths() {
    let report = StepReport {
        id: "test.fixture".to_string(),
        name: "focused check".to_string(),
        command: vec!["cargo".to_string(), "check".to_string()],
        evidence_policy: "maintenance-command".to_string(),
        optional_capability: false,
        evidence: Some("qualified by command exit contract".to_string()),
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
        id: "test.fixture".to_string(),
        name: "focused check".to_string(),
        command: vec!["cargo".to_string(), "check".to_string()],
        evidence_policy: "maintenance-command".to_string(),
        optional_capability: false,
        evidence: None,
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
        id: "test.fixture".to_string(),
        name: "focused check".to_string(),
        command: vec!["cargo".to_string(), "check".to_string()],
        evidence_policy: "maintenance-command".to_string(),
        optional_capability: false,
        evidence: None,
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
        mode: VerifyMode::Check,
        duration: Duration::from_secs(2),
        log_dir: PathBuf::from("target/logs"),
        reports: vec![StepReport {
            id: "test.fixture".to_string(),
            name: "focused check".to_string(),
            command: vec!["cargo".to_string(), "check".to_string()],
            evidence_policy: "maintenance-command".to_string(),
            optional_capability: false,
            evidence: Some("qualified by command exit contract".to_string()),
            duration: Duration::from_secs(1),
            outcome: StepOutcome::Passed,
            stdout_log: Some(PathBuf::from("target/logs/stdout.log")),
            stderr_log: Some(PathBuf::from("target/logs/stderr.log")),
        }],
    };

    let output = format_summary(&summary);

    assert_eq!(output.matches("target/logs").count(), 1);
    assert!(output.starts_with("check fast passed"));
    assert!(
        output.contains("1 of 1 step executed and passed, 0 cached\n"),
        "unexpected summary: {output}"
    );
    assert!(output.ends_with("logs: target/logs\n"));
    assert!(!output.contains("focused check"));
    assert!(!output.contains("stdout.log"));
    assert!(!output.contains("summary:"));
    assert_eq!(
        summary.to_json()["steps"][0]["optionalCapability"],
        false
    );
}

#[test]
fn summary_states_the_cached_count_only_when_steps_were_reused() {
    let cached = |name: &str| StepReport {
        id: "test.fixture".to_string(),
        name: name.to_string(),
        command: vec!["cargo".to_string(), "check".to_string()],
        evidence_policy: "maintenance-command".to_string(),
        optional_capability: false,
        evidence: None,
        duration: Duration::ZERO,
        outcome: StepOutcome::Cached,
        stdout_log: None,
        stderr_log: None,
    };
    let executed = StepReport {
        id: "test.fixture".to_string(),
        name: "fresh check".to_string(),
        command: vec!["cargo".to_string(), "check".to_string()],
        evidence_policy: "maintenance-command".to_string(),
        optional_capability: false,
        evidence: Some("qualified by command exit contract".to_string()),
        duration: Duration::from_millis(12),
        outcome: StepOutcome::Passed,
        stdout_log: None,
        stderr_log: None,
    };
    let summarize = |reports: Vec<StepReport>| VerifySummary {
        tier: VerifyTier::Fast,
        mode: VerifyMode::Check,
        duration: Duration::from_secs(2),
        log_dir: PathBuf::from("target/logs"),
        reports,
    };

    let reused = summarize(vec![cached("first"), cached("second"), executed.clone()]);
    let output = format_summary(&reused);
    assert!(
        output.contains(
            "2 of 3 steps cached (matching step, policy, inputs, and artifacts from their last pass; evidence not re-evaluated); use --all to re-run everything\n"
        ),
        "unexpected summary: {output}"
    );
    assert!(output.starts_with("check fast passed"));
    assert!(
        output.contains("1 of 3 steps executed and passed, 2 cached\n"),
        "unexpected summary: {output}"
    );
    assert!(output.ends_with("logs: target/logs\n"));
    assert_eq!(reused.to_json()["cachedSteps"], 2);

    let single = summarize(vec![cached("only")]);
    let output = format_summary(&single);
    assert!(output.contains("1 of 1 step cached ("));
    assert!(
        output.contains("0 of 1 step executed and passed, 1 cached\n"),
        "unexpected summary: {output}"
    );

    let executed_only = summarize(vec![executed]);
    let output = format_summary(&executed_only);
    assert!(
        !output.contains("use --all to re-run everything"),
        "unexpected summary: {output}"
    );
    assert!(
        output.contains("1 of 1 step executed and passed, 0 cached\n"),
        "unexpected summary: {output}"
    );
    assert_eq!(executed_only.to_json()["cachedSteps"], 0);
}

#[test]
fn summary_splits_executed_cached_and_unavailable_steps() {
    let report = |name: &str, outcome: StepOutcome| StepReport {
        id: "test.fixture".to_string(),
        name: name.to_string(),
        command: vec!["cargo".to_string(), "check".to_string()],
        evidence_policy: "maintenance-command".to_string(),
        optional_capability: false,
        evidence: None,
        duration: Duration::from_millis(3),
        outcome,
        stdout_log: None,
        stderr_log: None,
    };
    let summary = VerifySummary {
        tier: VerifyTier::AllAvailable,
        mode: VerifyMode::Check,
        duration: Duration::from_secs(3),
        log_dir: PathBuf::from("target/logs"),
        reports: vec![
            report("fresh check", StepOutcome::Passed),
            report("second fresh check", StepOutcome::Passed),
            report("reused check", StepOutcome::Cached),
            report(
                "graphical check",
                StepOutcome::Unavailable("no graphical session".to_string()),
            ),
        ],
    };

    let output = format_summary(&summary);

    assert!(output.starts_with("check all passed"));
    assert!(
        output.contains("2 of 4 steps executed and passed, 1 cached, 1 unavailable\n"),
        "unexpected summary: {output}"
    );
    assert!(
        output.contains("1 of 4 steps cached ("),
        "unexpected summary: {output}"
    );
    assert!(output.ends_with("logs: target/logs\n"));

    let json = summary.to_json();
    assert_eq!(json["executedPassedSteps"], 2);
    assert_eq!(json["cachedSteps"], 1);
    assert_eq!(json["unavailableSteps"], 1);
}

#[test]
fn tolerated_unavailable_summary_names_the_step_id_that_did_not_run() {
    let skipped_id = "breadth.fixture.unavailable";
    let summary = VerifySummary {
        tier: VerifyTier::AllAvailable,
        mode: VerifyMode::Check,
        duration: Duration::from_secs(1),
        log_dir: PathBuf::from("target/logs"),
        reports: vec![StepReport {
            id: skipped_id.to_string(),
            name: "unavailable breadth fixture".to_string(),
            command: vec!["cargo".to_string(), "test".to_string()],
            evidence_policy: "required-capability".to_string(),
            optional_capability: false,
            evidence: None,
            duration: Duration::from_millis(1),
            outcome: StepOutcome::Unavailable("not on this host".to_string()),
            stdout_log: None,
            stderr_log: None,
        }],
    };

    assert!(summary.passed());
    let output = format_summary(&summary);
    assert!(
        output.contains(&format!("unavailable steps not run:\n  {skipped_id}\n")),
        "unexpected summary: {output}"
    );
    assert_eq!(summary.to_json()["unavailableStepIds"][0], skipped_id);
}

#[test]
fn filters_verify_steps_only_by_stable_id() {
    let steps = vec![
        Step::command(
            "filter.alpha",
            "display-only-selector",
            "program-only-selector",
            vec!["argument-only-selector"],
        ),
        Step::command(
            "filter.beta",
            "unrelated display",
            "unrelated-program",
            vec!["unrelated-argument"],
        ),
    ];

    let only = filter_steps(steps.clone(), &["FILTER.ALPHA".into()], &[]).unwrap();
    assert_eq!(only.len(), 1);
    assert_eq!(only[0].id.as_str(), "filter.alpha");

    let skipped = filter_steps(steps.clone(), &[], &["filter.alpha".into()]).unwrap();
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].id.as_str(), "filter.beta");

    for unstable_text in [
        "display-only-selector",
        "program-only-selector",
        "argument-only-selector",
    ] {
        assert!(
            filter_steps(steps.clone(), &[unstable_text.into()], &[]).is_err(),
            "unstable step text `{unstable_text}` selected a step"
        );
        let unchanged = filter_steps(steps.clone(), &[], &[unstable_text.into()]).unwrap();
        assert_eq!(
            unchanged.len(),
            steps.len(),
            "unstable step text `{unstable_text}` skipped a step"
        );
    }
}

#[test]
fn verify_plan_json_describes_selected_steps() {
    let options =
        VerifyOptions::parse_plan(vec!["gpu".into(), "--json".into(), "--timeout=12".into()])
            .unwrap();
    let steps = filter_steps(options.tier.steps(), &["ordered-compute".into()], &[]).unwrap();
    let plan = verify_plan_json(options.tier, &steps, &options);

    assert_eq!(plan["tier"], "gpu");
    assert_eq!(plan["mode"], "plan");
    assert_eq!(
        plan["host"],
        current_host_triple()
            .map(serde_json::Value::from)
            .unwrap_or_default()
    );
    assert_eq!(plan["steps"].as_array().unwrap().len(), 1);
    assert_eq!(plan["steps"][0]["timeoutSeconds"], 12);
    assert_eq!(plan["steps"][0]["requires"], "headless");
}

#[test]
fn step_run_classifies_nonzero_exit() {
    let temp = tempfile::tempdir().unwrap();
    let step = test_step("controlled failure", "sh", vec!["-c", "exit 7"]);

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
fn linux_x86_64_host_requirement_reports_unavailable_elsewhere() {
    let temp = tempfile::tempdir().unwrap();
    let step = test_step("host-gated command", "sh", vec!["-c", "true"])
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

    if cfg!(all(
        target_os = "linux",
        target_arch = "x86_64",
        target_env = "gnu"
    )) {
        assert_eq!(report.outcome, StepOutcome::Passed);
    } else {
        assert_eq!(
            report.outcome,
            StepOutcome::Unavailable(format!(
                "requires an x86_64 GNU/Linux host; current host is {} {}",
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
    assert_eq!(steps.len(), 8);
    let fixture = steps
        .iter()
        .find(|step| step.id.as_str() == "coreclr.fixture-import-worker")
        .expect("CoreCLR tier must provision the product's exact worker sibling");
    assert_eq!(fixture.required_artifacts[0].path, IMPORT_FIXTURE_WORKER);
    assert!(
        fixture.produced_artifacts.is_empty(),
        "the staged sibling is the directory Cargo chose, not a modeled workspace path"
    );
    assert!(
        fixture.no_cache,
        "an undeclared destination cannot be proven present by a cached pass"
    );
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
        assert!(step.workspace_env.is_empty());
        assert!(
            step.required_artifacts.is_empty(),
            "the sibling worker is asserted by its staging command, not modeled here"
        );
        assert!(step.timeout >= Duration::from_secs(300));
    }
}

#[test]
fn gpu_subtiers_match_combined_gpu_tier() {
    assert_eq!(gpu_runtime_steps().len(), 1);
    assert_eq!(gpu_readback_steps().len(), 2);
    assert_eq!(gpu_shell_steps().len(), 4);

    let expected = [
        gpu_runtime_steps(),
        gpu_readback_steps(),
        gpu_suite_steps(),
        gpu_inventory_steps(),
        gpu_shell_steps(),
    ]
    .concat();
    let combined = gpu_steps();
    assert_eq!(combined, expected);
    let data_path = gpu_readback_steps()
        .into_iter()
        .find(|step| step.name == "GPU ordered compute-copy-readback contract")
        .expect("GPU readback tier must exercise the ordered data path");
    assert!(data_path.args.contains(&"--ignored"));
    assert!(data_path.args.contains(&"--exact"));
    assert!(!data_path.args.contains(&"--test-threads=1"));
    assert!(data_path.no_cache);
    assert_eq!(VerifyTier::GpuRuntime.steps(), gpu_runtime_steps());
    assert_eq!(VerifyTier::GpuReadback.steps(), gpu_readback_steps());
    assert_eq!(VerifyTier::GpuShell.steps(), gpu_shell_steps());
}
