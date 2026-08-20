
use super::aggregation::aggregate_measurements;
use super::comparison::{
    confidence_interval_half_width_percentage, delta_percentage, exceeds_threshold,
};
use super::*;

fn baseline_case(median_ns: f64, lower_bound_ns: f64, upper_bound_ns: f64) -> BaselineCase {
    BaselineCase {
        median_ns,
        confidence_interval: MedianConfidenceInterval {
            lower_bound_ns,
            upper_bound_ns,
        },
        spread_pct: 0.0,
        repeat_count: 1,
    }
}

fn repeated_baseline_case(
    median_ns: f64,
    lower_bound_ns: f64,
    upper_bound_ns: f64,
    spread_pct: f64,
    repeat_count: usize,
) -> BaselineCase {
    BaselineCase {
        median_ns,
        confidence_interval: MedianConfidenceInterval {
            lower_bound_ns,
            upper_bound_ns,
        },
        spread_pct,
        repeat_count,
    }
}

fn criterion_median(median_ns: f64, lower_bound_ns: f64, upper_bound_ns: f64) -> CriterionMedian {
    CriterionMedian {
        median_ns,
        confidence_interval: MedianConfidenceInterval {
            lower_bound_ns,
            upper_bound_ns,
        },
    }
}

fn write_estimates(path: &Path, median_ns: f64, lower_bound_ns: f64, upper_bound_ns: f64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
            path,
            format!(
                r#"{{"median":{{"point_estimate":{median_ns},"confidence_interval":{{"confidence_level":0.95,"lower_bound":{lower_bound_ns},"upper_bound":{upper_bound_ns}}}}}}}"#
            ),
        )
        .unwrap();
}

#[test]
fn criterion_estimates_are_indexed_by_leaf_basename() {
    let target = tempfile::tempdir().unwrap();
    let direct = target
        .path()
        .join("criterion/group/ecs.change-readers.0/new/estimates.json");
    let targeted = target.path().join(
        "x86_64-unknown-linux-gnu/criterion/group/transform.deep-chain-8192.2d/new/estimates.json",
    );
    write_estimates(&direct, 12_345.6, 12_300.0, 12_400.0);
    write_estimates(&targeted, 98_765.4, 98_700.0, 98_800.0);

    assert_eq!(
        read_median(&direct).unwrap(),
        criterion_median(12_345.6, 12_300.0, 12_400.0)
    );
    assert_eq!(
        read_current_medians(target.path()).unwrap(),
        BTreeMap::from([
            (
                "ecs.change-readers.0".to_string(),
                criterion_median(12_345.6, 12_300.0, 12_400.0),
            ),
            (
                "transform.deep-chain-8192.2d".to_string(),
                criterion_median(98_765.4, 98_700.0, 98_800.0),
            ),
        ])
    );
}

#[test]
fn repeated_measurements_select_the_minimum_and_compute_spread() {
    let measurement = aggregate_measurements(
        "repeated.case",
        &[
            criterion_median(105.0, 104.0, 106.0),
            criterion_median(100.0, 98.0, 101.0),
            criterion_median(110.0, 109.0, 112.0),
        ],
    )
    .unwrap();

    assert_eq!(
        measurement,
        repeated_baseline_case(100.0, 98.0, 101.0, 10.0, 3)
    );
}

#[test]
fn one_measurement_has_zero_spread() {
    let measurement =
        aggregate_measurements("single.case", &[criterion_median(100.0, 99.0, 101.0)]).unwrap();

    assert_eq!(measurement, baseline_case(100.0, 99.0, 101.0));
    assert_eq!(measurement.spread_pct, 0.0);
}

#[test]
fn delta_percentage_is_negative_for_an_improvement() {
    assert_eq!(delta_percentage(100.0, 90.0), -10.0);
    assert_eq!(delta_percentage(100.0, 140.0), 40.0);
}

#[test]
fn confidence_interval_half_width_is_percentage_of_median() {
    assert_eq!(
        confidence_interval_half_width_percentage(baseline_case(100.0, 80.0, 110.0)),
        15.0
    );
}

#[test]
fn threshold_boundary_is_not_a_regression() {
    assert!(!exceeds_threshold(100.0, 105.0, 5.0));
    assert!(!exceeds_threshold(1.0, 1.05, 5.0));
    assert!(exceeds_threshold(100.0, 105.01, 5.0));
}

#[test]
fn record_merges_with_an_existing_baseline() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("acacia-dev/bench/baseline.json");
    let existing = BaselineFile {
        schema_version: BASELINE_SCHEMA_VERSION,
        cases: BTreeMap::from([("unrelated.case".to_string(), baseline_case(10.0, 9.0, 11.0))]),
    };
    write_baseline(&path, &existing).unwrap();

    record(
        &path,
        &[CaseMedian {
            id: "selected.case".to_string(),
            measurement: baseline_case(20.0, 19.0, 21.0),
        }],
    )
    .unwrap();

    let merged = read_baseline_for_compare(&path).unwrap();
    assert_eq!(merged.cases["unrelated.case"].median_ns, 10.0);
    assert_eq!(merged.cases["selected.case"].median_ns, 20.0);
}

#[test]
fn missing_case_errors_name_the_case_and_recovery() {
    let missing = "ecs.change-readers.0".to_string();
    let error = select_medians(std::slice::from_ref(&missing), &BTreeMap::new()).unwrap_err();
    assert_eq!(
        error,
        "benchmark case 'ecs.change-readers.0' has no Criterion result; the benchmark did not run"
    );

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("baseline.json");
    write_baseline(&path, &BaselineFile::default()).unwrap();
    let selected = [CaseMedian {
        id: missing,
        measurement: baseline_case(20.0, 19.0, 21.0),
    }];
    let error = compare(&path, &selected, 5.0, 15.0).unwrap_err();
    assert_eq!(
            error,
            "benchmark case 'ecs.change-readers.0' is absent from the baseline; record a baseline first"
        );
}

#[test]
fn old_schemas_tell_user_to_rerecord() {
    let path = Path::new("baseline.json");
    for version in [1, 2] {
        let text = format!(
            r#"{{"schema_version":{version},"cases":{{"old.case":{{"median_ns":10.0}}}}}}"#
        );
        let error = parse_baseline(path, &text).unwrap_err();

        assert_eq!(
                error,
                format!(
                    "unsupported benchmark baseline schema {version}; expected 3; remove the old baseline, then re-record it with --baseline record"
                )
            );
    }
}
