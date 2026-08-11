use std::{
    io::{self, Write},
    path::Path,
};

use super::{read_baseline_for_compare, BaselineCase, CaseMedian, MedianConfidenceInterval};

struct Comparison {
    id: String,
    baseline_ns: f64,
    current_ns: f64,
    delta_percent: f64,
    baseline_ci_percent: f64,
    baseline_spread_percent: f64,
    current_spread_percent: f64,
    deciding_spread_percent: f64,
}

pub(super) fn compare(
    path: &Path,
    selected: &[CaseMedian],
    threshold: f64,
    spread_bound: f64,
) -> Result<(), String> {
    let stdout = io::stdout();
    let mut stdout = stdout.lock();
    let result = compare_to_writer(path, selected, threshold, spread_bound, &mut stdout);
    stdout
        .flush()
        .map_err(|error| format!("flush benchmark comparison output: {error}"))?;
    result
}

pub(super) fn compare_to_writer(
    path: &Path,
    selected: &[CaseMedian],
    threshold: f64,
    spread_bound: f64,
    output: &mut impl Write,
) -> Result<(), String> {
    let baseline = read_baseline_for_compare(path)?;
    let comparisons = selected
        .iter()
        .map(|case| {
            let baseline_case = baseline.cases.get(&case.id).ok_or_else(|| {
                format!(
                    "benchmark case '{}' is absent from the baseline; record a baseline first",
                    case.id
                )
            })?;
            validate_baseline_case(&case.id, *baseline_case)?;
            Ok(Comparison {
                id: case.id.clone(),
                baseline_ns: baseline_case.median_ns,
                current_ns: case.measurement.median_ns,
                delta_percent: delta_percentage(
                    baseline_case.median_ns,
                    case.measurement.median_ns,
                ),
                baseline_ci_percent: confidence_interval_half_width_percentage(*baseline_case),
                baseline_spread_percent: baseline_case.spread_pct,
                current_spread_percent: case.measurement.spread_pct,
                deciding_spread_percent: baseline_case.spread_pct.max(case.measurement.spread_pct),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut regressions = Vec::new();
    let mut gated = 0;
    let mut unstable = 0;
    for comparison in &comparisons {
        writeln!(
            output,
            "CASE {} baseline={}ns current={}ns delta={:+.2}% ci=+/-{:.2}% baseline_spread={:.2}% current_spread={:.2}%",
            comparison.id,
            comparison.baseline_ns,
            comparison.current_ns,
            comparison.delta_percent,
            comparison.baseline_ci_percent,
            comparison.baseline_spread_percent,
            comparison.current_spread_percent
        )
        .map_err(|error| format!("write benchmark comparison output: {error}"))?;
        if comparison.deciding_spread_percent > spread_bound {
            unstable += 1;
            writeln!(
                output,
                "UNSTABLE {} spread={:.2}% exceeds spread bound {}%; not gated",
                comparison.id, comparison.deciding_spread_percent, spread_bound
            )
            .map_err(|error| format!("write benchmark comparison output: {error}"))?;
        } else {
            gated += 1;
            if exceeds_threshold(comparison.baseline_ns, comparison.current_ns, threshold) {
                regressions.push(comparison);
            }
        }
    }
    for regression in &regressions {
        writeln!(
            output,
            "REGRESSION {} {:+.2}% exceeds {}%",
            regression.id, regression.delta_percent, threshold
        )
        .map_err(|error| format!("write benchmark comparison output: {error}"))?;
    }
    writeln!(
        output,
        "SUMMARY gated={} excluded_as_unstable={}",
        gated, unstable
    )
    .map_err(|error| format!("write benchmark comparison output: {error}"))?;
    if regressions.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} benchmark case(s) regressed beyond {}%",
            regressions.len(),
            threshold
        ))
    }
}

pub(super) fn delta_percentage(baseline_ns: f64, current_ns: f64) -> f64 {
    (current_ns - baseline_ns) / baseline_ns * 100.0
}

pub(super) fn confidence_interval_half_width_percentage(case: BaselineCase) -> f64 {
    (case.confidence_interval.upper_bound_ns - case.confidence_interval.lower_bound_ns)
        / 2.0
        / case.median_ns
        * 100.0
}

fn validate_baseline_case(id: &str, case: BaselineCase) -> Result<(), String> {
    if !case.median_ns.is_finite() || case.median_ns <= 0.0 {
        return Err(format!(
            "benchmark baseline case '{id}' must have a finite, positive median"
        ));
    }
    validate_confidence_interval(
        case.confidence_interval,
        &format!("benchmark baseline case '{id}'"),
    )?;
    if !case.spread_pct.is_finite() || case.spread_pct < 0.0 {
        return Err(format!(
            "benchmark baseline case '{id}' must have a finite, non-negative spread"
        ));
    }
    if case.repeat_count == 0 {
        return Err(format!(
            "benchmark baseline case '{id}' must have a positive repeat count"
        ));
    }
    Ok(())
}

pub(super) fn validate_confidence_interval(
    confidence_interval: MedianConfidenceInterval,
    label: &str,
) -> Result<(), String> {
    let lower = confidence_interval.lower_bound_ns;
    let upper = confidence_interval.upper_bound_ns;
    if !lower.is_finite() || !upper.is_finite() || lower <= 0.0 || upper <= 0.0 {
        return Err(format!(
            "{label} confidence interval bounds must be finite and positive"
        ));
    }
    if lower > upper {
        return Err(format!(
            "{label} confidence interval lower bound must not exceed its upper bound"
        ));
    }
    Ok(())
}

pub(super) fn exceeds_threshold(baseline_ns: f64, current_ns: f64, threshold: f64) -> bool {
    current_ns > baseline_ns * (1.0 + threshold / 100.0)
}

#[cfg(test)]
mod tests {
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
                cases: BTreeMap::from([(
                    "gated.case".to_string(),
                    case(100.0, 99.0, 101.0, 8.0, 3),
                )]),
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
}
