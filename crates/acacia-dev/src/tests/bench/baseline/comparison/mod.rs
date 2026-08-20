
use std::collections::BTreeMap;

use super::super::{write_baseline, BaselineFile, BASELINE_SCHEMA_VERSION};
use super::*;

fn case(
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

#[test]
fn spread_exclusion_does_not_prevent_another_case_from_being_gated() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("baseline.json");
    write_baseline(
        &path,
        &BaselineFile {
            schema_version: BASELINE_SCHEMA_VERSION,
            cases: BTreeMap::from([
                ("gated.case".to_string(), case(100.0, 80.0, 120.0, 0.0, 1)),
                (
                    "unstable.case".to_string(),
                    case(100.0, 99.0, 101.0, 8.0, 3),
                ),
            ]),
        },
    )
    .unwrap();
    let selected = [
        CaseMedian {
            id: "gated.case".to_string(),
            measurement: case(106.0, 105.0, 107.0, 0.0, 1),
        },
        CaseMedian {
            id: "unstable.case".to_string(),
            measurement: case(200.0, 198.0, 202.0, 2.0, 3),
        },
    ];
    let mut output = Vec::new();

    let error = compare_to_writer(&path, &selected, 5.0, 5.0, &mut output).unwrap_err();

    assert_eq!(error, "1 benchmark case(s) regressed beyond 5%");
    assert_eq!(
            String::from_utf8(output).unwrap(),
            "CASE gated.case baseline=100ns current=106ns delta=+6.00% ci=+/-20.00% baseline_spread=0.00% current_spread=0.00%\n\
CASE unstable.case baseline=100ns current=200ns delta=+100.00% ci=+/-1.00% baseline_spread=8.00% current_spread=2.00%\n\
UNSTABLE unstable.case spread=8.00% exceeds spread bound 5%; not gated\n\
REGRESSION gated.case +6.00% exceeds 5%\n\
SUMMARY gated=1 excluded_as_unstable=1\n"
        );
}

#[test]
fn spread_above_regression_threshold_but_within_bound_is_gated() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("baseline.json");
    write_baseline(
        &path,
        &BaselineFile {
            schema_version: BASELINE_SCHEMA_VERSION,
            cases: BTreeMap::from([("gated.case".to_string(), case(100.0, 99.0, 101.0, 8.0, 3))]),
        },
    )
    .unwrap();
    let selected = [CaseMedian {
        id: "gated.case".to_string(),
        measurement: case(106.0, 105.0, 107.0, 2.0, 3),
    }];
    let mut output = Vec::new();

    let error = compare_to_writer(&path, &selected, 5.0, 15.0, &mut output).unwrap_err();

    assert_eq!(error, "1 benchmark case(s) regressed beyond 5%");
    assert_eq!(
            String::from_utf8(output).unwrap(),
            "CASE gated.case baseline=100ns current=106ns delta=+6.00% ci=+/-1.00% baseline_spread=8.00% current_spread=2.00%\n\
REGRESSION gated.case +6.00% exceeds 5%\n\
SUMMARY gated=1 excluded_as_unstable=0\n"
        );
}
