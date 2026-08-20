use super::*;

fn cargo_target_dir_env(command: &Command) -> Option<PathBuf> {
    command
        .get_envs()
        .find(|(key, _)| key.to_str() == Some("CARGO_TARGET_DIR"))
        .and_then(|(_, value)| value.map(PathBuf::from))
}

#[test]
fn rust_coverage_plan_isolates_the_target_dir() {
    let plan = RustCoveragePlan::new(
        Path::new("/ws"),
        Path::new("/ws/coverage/rust"),
        &CoverageOptions::default(),
    );

    assert_eq!(plan.target_dir, Path::new("/ws/target/coverage"));
}

#[test]
fn every_rust_coverage_command_carries_the_isolated_target_dir() {
    let root = Path::new("/ws");
    let plan = RustCoveragePlan::new(
        root,
        Path::new("/ws/coverage/rust"),
        &CoverageOptions {
            emit_html: true,
            ..CoverageOptions::default()
        },
    );
    let expected = root.join("target").join("coverage");

    for args in [
        &plan.clean,
        &plan.measure,
        &plan.lcov,
        &plan.summary,
        plan.html.as_ref().expect("html command present"),
    ] {
        let command = plan.cargo(root, args);
        assert_eq!(command.get_program().to_str(), Some("cargo"));
        assert_eq!(
            cargo_target_dir_env(&command).as_deref(),
            Some(expected.as_path())
        );
    }
}

#[test]
fn every_report_command_survives_one_unreadable_profile() {
    let plan = RustCoveragePlan::new(
        Path::new("/ws"),
        Path::new("/ws/coverage/rust"),
        &CoverageOptions {
            emit_html: true,
            ..CoverageOptions::default()
        },
    );

    for args in [
        &plan.lcov,
        &plan.summary,
        plan.html.as_ref().expect("html command present"),
    ] {
        let mode = args
            .iter()
            .position(|arg| arg == "--failure-mode")
            .expect("report command sets an explicit profile-merge failure mode");
        assert_eq!(args.get(mode + 1).map(String::as_str), Some("all"));
    }
}

#[test]
fn rust_coverage_commands_use_llvm_cov_subcommands() {
    let plan = RustCoveragePlan::new(
        Path::new("/ws"),
        Path::new("/ws/coverage/rust"),
        &CoverageOptions::default(),
    );

    let clean: Vec<&str> = plan.clean.iter().map(String::as_str).collect();
    assert_eq!(clean, ["llvm-cov", "clean", "--workspace"]);
    let measure: Vec<&str> = plan.measure.iter().map(String::as_str).collect();
    assert_eq!(
        measure,
        [
            "llvm-cov",
            "--no-report",
            "--ignore-run-fail",
            "--workspace"
        ]
    );
    assert!(plan.lcov.iter().any(|arg| arg == "--lcov"));
    assert!(plan.summary.iter().any(|arg| arg == "--summary-only"));
    assert!(plan.html.is_none());
}

#[test]
fn rust_coverage_scopes_measure_to_a_single_package() {
    let plan = RustCoveragePlan::new(
        Path::new("/ws"),
        Path::new("/ws/coverage/rust"),
        &CoverageOptions {
            rust_package: Some("acacia-node".to_string()),
            ..CoverageOptions::default()
        },
    );

    assert!(plan
        .measure
        .windows(2)
        .any(|pair| pair == ["--package".to_string(), "acacia-node".to_string()]));
    assert!(plan.measure.iter().all(|arg| arg != "--workspace"));
}
