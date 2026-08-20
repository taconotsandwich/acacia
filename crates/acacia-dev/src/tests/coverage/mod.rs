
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

#[test]
fn parses_coverage_options() {
    let defaults = CoverageOptions::parse(Vec::new()).unwrap();
    assert!(defaults.run_rust && defaults.run_dotnet);
    let options = CoverageOptions::parse(vec!["--rust-only".into(), "--html".into()]).unwrap();

    assert!(options.run_rust);
    assert!(!options.run_dotnet);
    assert!(options.emit_html);
    assert!(!options.open_html);
    assert!(CoverageOptions::parse(vec!["help".into()]).unwrap().help);

    let both = CoverageOptions::parse(vec!["--rust-only".into(), "--dotnet-only".into()]).unwrap();
    assert!(!both.run_rust);
    assert!(!both.run_dotnet);
}

#[test]
fn coverage_open_implies_html() {
    let options = CoverageOptions::parse(vec!["--open".into()]).unwrap();

    assert!(options.emit_html);
    assert!(options.open_html);
}

#[test]
fn coverage_package_option_requires_value() {
    let error = CoverageOptions::parse(vec!["--package".into()]).unwrap_err();
    assert_eq!(
        error,
        "coverage: a value is required for '--package <RUST_PACKAGE>' but none was supplied"
    );
    assert!(CoverageOptions::parse(vec!["--package=acacia-node".into()]).is_err());
    assert!(CoverageOptions::parse(vec!["-pacacia-node".into()]).is_err());
}

#[test]
fn coverage_check_is_rust_only() {
    let options = CoverageOptions::parse(vec!["--check".into()]).unwrap();

    assert!(options.check);
    assert!(options.run_rust);
    assert!(!options.run_dotnet);
}

#[test]
fn coverage_check_rejects_package() {
    let result = CoverageOptions::parse(vec![
        "--check".into(),
        "--package".into(),
        "acacia-node".into(),
    ]);

    assert_eq!(
        result.unwrap_err(),
        "--check enforces the whole Rust workspace floor; remove --package"
    );
}

#[test]
fn coverage_check_rejects_dotnet_only() {
    let result = CoverageOptions::parse(vec!["--check".into(), "--dotnet-only".into()]);

    assert_eq!(
        result.unwrap_err(),
        "--check enforces the Rust workspace floor; it cannot combine with --dotnet-only"
    );
}

const SUMMARY_ABOVE_FLOOR: &str = "\
Filename                Regions Missed  Cover Functions Missed  Cover  Lines Missed  Cover
-----------------------------------------------------------------------------------------
crates/a/src/lib.rs         100     20 80.00%        50     10 80.00%    200     40 80.00%
-----------------------------------------------------------------------------------------
TOTAL                      5000   1000 80.00%      2000    400 80.00%  10000   2868 71.32%
";

const SUMMARY_BELOW_FLOOR: &str = "\
Filename                Regions Missed  Cover Functions Missed  Cover  Lines Missed  Cover
-----------------------------------------------------------------------------------------
crates/a/src/lib.rs         100     40 60.00%        50     20 60.00%    200     80 60.00%
-----------------------------------------------------------------------------------------
TOTAL                      5000   2000 60.00%      2000    800 60.00%  10000   3050 69.50%
";

#[test]
fn parses_total_line_coverage_above_floor() {
    let measured = parse_total_line_coverage(SUMMARY_ABOVE_FLOOR).unwrap();

    assert!((measured - 71.32).abs() < 1e-9);
    assert!(enforce_coverage_floor(SUMMARY_ABOVE_FLOOR, COVERAGE_FLOOR_PCT).is_ok());
}

#[test]
fn enforce_coverage_floor_fails_below_floor() {
    let measured = parse_total_line_coverage(SUMMARY_BELOW_FLOOR).unwrap();

    assert!((measured - 69.50).abs() < 1e-9);
    assert!(enforce_coverage_floor(SUMMARY_BELOW_FLOOR, COVERAGE_FLOOR_PCT).is_err());
}

#[test]
fn parse_total_line_coverage_errors_when_total_row_missing() {
    let no_total = "\
Filename                Regions Missed  Cover Functions Missed  Cover  Lines Missed  Cover
crates/a/src/lib.rs         100     20 80.00%        50     10 80.00%    200     40 80.00%
";

    assert!(parse_total_line_coverage(no_total).is_err());
}

#[test]
fn parse_total_line_coverage_errors_on_malformed_percent() {
    let malformed = "TOTAL 5000 1000 80.00% 2000 400 80.00% 10000 2868 not-a-percent\n";

    assert!(parse_total_line_coverage(malformed).is_err());
}

#[test]
fn parse_total_line_coverage_errors_on_non_numeric_percent() {
    let non_numeric = "TOTAL 5000 1000 80.00% 2000 400 80.00% 10000 2868 abc%\n";

    assert!(parse_total_line_coverage(non_numeric).is_err());
}
