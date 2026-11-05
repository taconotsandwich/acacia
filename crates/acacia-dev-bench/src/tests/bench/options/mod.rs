use super::*;

fn strings<const N: usize>(args: [&str; N]) -> Vec<String> {
    args.into_iter().map(str::to_string).collect()
}

#[test]
fn parses_set_and_unavailability_constraints() {
    let options =
        BenchOptions::parse(strings(["--", "core", "--", "--allow-unavailable=gpu"])).unwrap();
    assert_eq!(options.set, "core");
    assert!(options.allowed_unavailable.contains("gpu"));
    assert_eq!(options.baseline, None);
    assert_eq!(options.regression_threshold, 5.0);
    assert_eq!(options.spread_bound, 15.0);
    assert_eq!(options.repeat, 1);
    assert!(!options.help);
    let options = BenchOptions::parse(strings([
        "core",
        "--baseline",
        "compare",
        "--regression-threshold",
        "7.5",
        "--spread-bound",
        "12.5",
    ]))
    .unwrap();
    assert_eq!(options.baseline, Some(BaselineMode::Compare));
    assert_eq!(options.regression_threshold, 7.5);
    assert_eq!(options.spread_bound, 12.5);
    assert_eq!(options.repeat, 1);
    let options =
        BenchOptions::parse(strings(["core", "--baseline=record", "--repeat=3"])).unwrap();
    assert_eq!(options.baseline, Some(BaselineMode::Record));
    assert_eq!(options.regression_threshold, 5.0);
    assert_eq!(options.spread_bound, 15.0);
    assert_eq!(options.repeat, 3);
    assert_eq!(
        BenchOptions::parse(strings(["--allow-unavailable=cpu"])).unwrap_err(),
        "unknown unavailable capability 'cpu'; expected gpu"
    );
    assert_eq!(
        BenchOptions::parse(strings([
            "--allow-unavailable",
            "gpu",
            "--allow-unavailable=gpu",
        ]))
        .unwrap_err(),
        "duplicate --allow-unavailable gpu"
    );
    assert_eq!(
        BenchOptions::parse(strings(["core", "network"])).unwrap_err(),
        "unexpected bench argument 'network'"
    );
    let error = BenchOptions::parse(strings(["--baseline=unknown"])).unwrap_err();
    assert!(error.contains("record"));
    assert!(error.contains("compare"));
    for threshold in ["-1", "NaN", "inf", "not-a-number"] {
        let error = BenchOptions::parse(strings([
            "--baseline=compare",
            &format!("--regression-threshold={threshold}"),
        ]))
        .unwrap_err();
        assert!(error.contains("finite, non-negative percentage"));
    }
    for spread_bound in ["-1", "NaN", "inf", "not-a-number"] {
        let error = BenchOptions::parse(strings([
            "--baseline=compare",
            &format!("--spread-bound={spread_bound}"),
        ]))
        .unwrap_err();
        assert!(error.contains("finite, non-negative percentage"));
    }
    assert_eq!(
        BenchOptions::parse(strings(["--regression-threshold=7.5"])).unwrap_err(),
        "--regression-threshold requires --baseline compare"
    );
    assert_eq!(
        BenchOptions::parse(strings(["--spread-bound=12.5"])).unwrap_err(),
        "--spread-bound requires --baseline compare"
    );
    assert_eq!(
        BenchOptions::parse(strings(["--baseline=record", "--spread-bound=12.5",])).unwrap_err(),
        "--spread-bound requires --baseline compare"
    );
    assert_eq!(
        BenchOptions::parse(strings(
            ["--baseline=record", "--regression-threshold=7.5",]
        ))
        .unwrap_err(),
        "--regression-threshold requires --baseline compare"
    );
}

#[test]
fn repeat_requires_a_baseline_and_is_bounded() {
    for repeat in ["0", "not-a-number", "11"] {
        let error = BenchOptions::parse(strings([
            "--baseline=record",
            &format!("--repeat={repeat}"),
        ]))
        .unwrap_err();
        assert!(error.contains("integer from 1 to 10"), "{error}");
    }
    assert_eq!(
        BenchOptions::parse(strings(["--repeat=3"])).unwrap_err(),
        "--repeat requires --baseline"
    );
}

#[test]
fn help_flags_preserve_argument_validation() {
    for flag in ["-h", "--help"] {
        assert!(BenchOptions::parse(strings(["--bogus", flag])).is_err());
        assert!(BenchOptions::parse(strings(["--baseline", flag])).is_err());
        let options = BenchOptions::parse(strings([flag])).unwrap();
        assert!(options.help);
        assert_eq!(options.baseline, None);
        assert_eq!(options.regression_threshold, 5.0);
        assert_eq!(options.spread_bound, 15.0);
        assert_eq!(options.repeat, 1);
        let options =
            acacia_dev_support::SelectionOptions::parse("bench list", &strings([flag])).unwrap();
        assert!(options.help);
        assert_eq!(options.selection, "all");
    }
}
