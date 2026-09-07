use super::*;

#[test]
fn parses_coverage_options() {
    let defaults = CoverageOptions::parse(Vec::new()).unwrap();
    assert!(defaults.run_rust && defaults.run_dotnet);
    let options = CoverageOptions::parse(vec!["--rust-only".into(), "--html".into()]).unwrap();

    assert!(options.run_rust);
    assert!(!options.run_dotnet);
    assert!(options.emit_html);
    assert!(!options.open_html);
    assert!(CoverageOptions::parse(vec!["--help".into()]).unwrap().help);

    assert!(CoverageOptions::parse(vec!["--rust-only".into(), "--dotnet-only".into()]).is_err());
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
    for args in [
        vec!["--package=acacia-node".into()],
        vec!["-pacacia-node".into()],
        vec!["--package".into(), "acacia-node".into()],
    ] {
        let options = CoverageOptions::parse(args).unwrap();
        assert_eq!(options.rust_package.as_deref(), Some("acacia-node"));
    }
}

#[test]
fn coverage_rejects_rust_options_in_dotnet_only_runs() {
    for option in ["--html", "--open", "--package=acacia-node"] {
        let result = CoverageOptions::parse(vec!["--dotnet-only".into(), option.into()]);
        assert!(result.is_err(), "accepted ignored option {option}");
    }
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
TOTAL                      5000   1000 80.00%      2000    400 80.00%  10000   3360 66.40%
";

const SUMMARY_BELOW_FLOOR: &str = "\
Filename                Regions Missed  Cover Functions Missed  Cover  Lines Missed  Cover
-----------------------------------------------------------------------------------------
crates/a/src/lib.rs         100     40 60.00%        50     20 60.00%    200     80 60.00%
-----------------------------------------------------------------------------------------
TOTAL                      5000   2000 60.00%      2000    800 60.00%  10000   3490 65.10%
";

#[test]
fn parses_total_line_coverage_above_floor() {
    let measured = parse_total_line_coverage(SUMMARY_ABOVE_FLOOR).unwrap();

    assert!((measured - 66.40).abs() < 1e-9);
    assert!(enforce_coverage_floor(SUMMARY_ABOVE_FLOOR, COVERAGE_FLOOR_PCT).is_ok());
}

#[test]
fn enforce_coverage_floor_fails_below_floor() {
    let measured = parse_total_line_coverage(SUMMARY_BELOW_FLOOR).unwrap();

    assert!((measured - 65.10).abs() < 1e-9);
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
