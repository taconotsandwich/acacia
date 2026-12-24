use super::*;

fn sample(metric: Metric, values: Vec<f64>) -> Sample {
    Sample {
        id: "case".into(),
        metric: metric.clone(),
        values,
        absolute_limit: None,
        minimum_limit: None,
        inconclusive: None,
        failed: None,
    }
}

#[test]
fn instruction_and_byte_regressions_use_five_percent() {
    for metric in [
        crate::test_support::metric("instructions"),
        crate::test_support::metric("bytes"),
    ] {
        let baseline = sample(metric.clone(), vec![100.0; 5]);
        assert_eq!(
            compare(&baseline, &sample(metric.clone(), vec![105.0; 5])).unwrap(),
            Verdict::Pass
        );
        assert_eq!(
            compare(&baseline, &sample(metric.clone(), vec![106.0; 5])).unwrap(),
            Verdict::Regression
        );
    }
}

#[test]
fn stable_timing_requires_confident_ten_percent_change() {
    let baseline = sample(crate::test_support::metric("nanoseconds"), vec![100.0; 5]);
    assert_eq!(
        compare(
            &baseline,
            &sample(crate::test_support::metric("nanoseconds"), vec![109.0; 5])
        )
        .unwrap(),
        Verdict::Pass
    );
    assert_eq!(
        compare(
            &baseline,
            &sample(crate::test_support::metric("nanoseconds"), vec![112.0; 5])
        )
        .unwrap(),
        Verdict::Regression
    );
}

#[test]
fn noisy_timing_is_inconclusive_even_if_it_looks_faster_or_slower() {
    let baseline = sample(crate::test_support::metric("nanoseconds"), vec![100.0; 5]);
    for scale in [0.1, 10.0] {
        let current = sample(
            crate::test_support::metric("nanoseconds"),
            vec![10.0 * scale, 200.0 * scale, 500.0 * scale, 1.0 * scale, 50.0 * scale],
        );
        assert!(matches!(
            compare(&baseline, &current).unwrap(),
            Verdict::Inconclusive(_)
        ));
    }
}

#[test]
fn environmental_noise_and_absolute_limits_cannot_pass() {
    let baseline = sample(crate::test_support::metric("nanoseconds"), vec![100.0; 5]);
    let mut current = sample(crate::test_support::metric("nanoseconds"), vec![100.0; 5]);
    current.absolute_limit = Some(90.0);
    assert_eq!(compare(&baseline, &current).unwrap(), Verdict::Regression);
    current.inconclusive = Some("busy host".into());
    assert_eq!(compare(&baseline, &current).unwrap(), Verdict::Regression);
}

#[test]
fn rejects_wrong_units_and_invalid_samples() {
    let baseline = sample(crate::test_support::metric("instructions"), vec![100.0; 5]);
    assert!(compare(&baseline, &sample(crate::test_support::metric("bytes"), vec![100.0; 5])).is_err());
    assert!(
        compare(
            &baseline,
            &sample(crate::test_support::metric("instructions"), vec![f64::NAN])
        )
        .is_err()
    );
}

#[test]
fn absolute_minimums_and_single_counter_violations_are_kept() {
    let baseline = sample(crate::test_support::metric("nanoseconds"), vec![30.0; 5]);
    let current = Sample {
        minimum_limit: Some(20.0),
        ..sample(crate::test_support::metric("nanoseconds"), vec![19.0; 5])
    };
    assert_eq!(compare(&baseline, &current).unwrap(), Verdict::Regression);
    let count = sample(crate::test_support::metric("count"), vec![0.0; 5]);
    let current = Sample {
        absolute_limit: Some(0.0),
        ..sample(crate::test_support::metric("count"), vec![0.0, 0.0, 1.0, 0.0, 0.0])
    };
    assert_eq!(compare(&count, &current).unwrap(), Verdict::Regression);
}

#[test]
fn time_outliers_cannot_hide_behind_a_mean_below_the_absolute_limit() {
    let baseline = sample(crate::test_support::metric("nanoseconds"), vec![99.0; 5]);
    let current = Sample {
        absolute_limit: Some(100.0),
        ..sample(
            crate::test_support::metric("nanoseconds"),
            vec![99.0, 99.0, 99.0, 99.0, 100.01],
        )
    };
    assert_eq!(compare(&baseline, &current).unwrap(), Verdict::Regression);
}

#[test]
fn correlated_quiet_pairs_use_the_confidence_of_their_actual_changes() {
    let baseline = sample(
        crate::test_support::metric("nanoseconds"),
        vec![98.0, 99.0, 100.0, 101.0, 102.0],
    );
    for (factor, verdict) in [(1.09, Verdict::Pass), (1.11, Verdict::Regression)] {
        let current = sample(
            crate::test_support::metric("nanoseconds"),
            baseline.values.iter().map(|before| before * factor).collect(),
        );
        assert_eq!(compare(&baseline, &current).unwrap(), verdict);
    }
    let current = sample(
        crate::test_support::metric("nanoseconds"),
        baseline.values.iter().rev().map(|before| before * 1.10).collect(),
    );
    assert!(matches!(
        compare(&baseline, &current).unwrap(),
        Verdict::Inconclusive(_)
    ));
}

#[test]
fn time_comparison_requires_complete_pairs_and_handles_zero_observations() {
    let baseline = sample(crate::test_support::metric("nanoseconds"), vec![0.0; 5]);
    assert_eq!(compare(&baseline, &baseline).unwrap(), Verdict::Pass);
    assert_eq!(
        compare(
            &baseline,
            &sample(crate::test_support::metric("nanoseconds"), vec![1.0; 5])
        )
        .unwrap(),
        Verdict::Regression
    );
    let baseline = sample(crate::test_support::metric("gpu-nanoseconds"), vec![100.0; 5]);
    assert!(matches!(
        compare(
            &baseline,
            &sample(crate::test_support::metric("gpu-nanoseconds"), vec![100.0; 6])
        )
        .unwrap(),
        Verdict::Inconclusive(_)
    ));
}

#[test]
fn one_noisy_time_observation_still_enforces_absolute_bounds() {
    for metric in [
        crate::test_support::metric("nanoseconds"),
        crate::test_support::metric("gpu-nanoseconds"),
        crate::test_support::metric("bytes"),
        crate::test_support::metric("count"),
        crate::test_support::metric("instructions"),
    ] {
        let mut current = sample(metric.clone(), vec![101.0]);
        current.absolute_limit = Some(100.0);
        current.inconclusive = Some("busy host".into());
        assert_eq!(absolute(&current).unwrap(), Some(Verdict::Regression));
    }
}

#[test]
fn a_custom_metric_uses_its_declared_direction_and_threshold() {
    use acacia_bench::registry::{Direction, Meaning, MetricDefinition, MetricTable};
    let id = Metric::from("completed-work");
    let definitions = MetricTable::from([(
        id.clone(),
        MetricDefinition {
            unit: "jobs".into(),
            meaning: Meaning::Counter,
            direction: Direction::Higher,
            relative_threshold: 0.05,
            ..MetricDefinition::default()
        },
    )]);
    let metric = id.resolve(&definitions).unwrap();
    let before = sample(metric.clone(), vec![100.0; 5]);
    assert_eq!(
        compare(&before, &sample(metric.clone(), vec![96.0; 5])).unwrap(),
        Verdict::Pass
    );
    assert_eq!(
        compare(&before, &sample(metric, vec![94.0; 5])).unwrap(),
        Verdict::Regression
    );
}

#[test]
fn a_millisecond_metric_uses_only_its_toml_pairing_and_noise_policy() {
    use acacia_bench::registry::{MetricDefinition, MetricTable};
    let definition: MetricDefinition = toml::from_str(
        r#"unit = "ms"
meaning = "time"
scale = 1000000
quiet = true
paired = true
noise = 0.05
minimum_repeats = 5
direction = "lower"
relative_threshold = 0.10
"#,
    )
    .unwrap();
    let id = Metric::from("response-ms");
    let metric = id.resolve(&MetricTable::from([(id.clone(), definition)])).unwrap();
    assert!(metric.time());
    assert!(metric.quiet());
    assert!(metric.paired());
    assert_eq!(metric.scale(), 1_000_000.0);
    let before = sample(metric.clone(), vec![100.0; 5]);
    assert_eq!(
        compare(&before, &sample(metric.clone(), vec![112.0; 5])).unwrap(),
        Verdict::Regression
    );
    for values in [vec![112.0; 4], vec![90.0, 130.0, 100.0, 120.0, 110.0]] {
        assert!(matches!(
            compare(&before, &sample(metric.clone(), values)).unwrap(),
            Verdict::Inconclusive(_)
        ));
    }
    let mut definition = metric.definition().unwrap().clone();
    definition.minimum_repeats = 7;
    let metric = id.resolve(&MetricTable::from([(id.clone(), definition)])).unwrap();
    let before = sample(metric.clone(), vec![100.0; 5]);
    assert_eq!(
        compare(&before, &sample(metric, vec![112.0; 5])).unwrap(),
        Verdict::Inconclusive("need at least 7 independent repeats".into())
    );
}

#[test]
fn storage_scale_changes_preserve_physical_value_comparisons() {
    let metric = crate::test_support::metric("nanoseconds");
    let baseline = sample(metric.clone(), vec![1000.0; 5]);
    let mut definition = metric.definition().unwrap().clone();
    definition.scale = 1000.0;
    definition.unit = "us".into();
    let scaled = metric
        .resolve(&std::collections::BTreeMap::from([(metric.clone(), definition)]))
        .unwrap();
    assert_eq!(
        compare(&baseline, &sample(scaled.clone(), vec![1.0; 5])).unwrap(),
        Verdict::Pass
    );
    assert_eq!(
        compare(&baseline, &sample(scaled, vec![1.12; 5])).unwrap(),
        Verdict::Regression
    );
}

#[test]
fn incompatible_metric_meaning_or_counter_units_are_inconclusive() {
    for id in ["nanoseconds", "count"] {
        let metric = crate::test_support::metric(id);
        let baseline = sample(metric.clone(), vec![1000.0; 5]);
        let mut definition = metric.definition().unwrap().clone();
        definition.unit = "unrelated-events".into();
        if metric.time() {
            definition.meaning = acacia_bench::registry::Meaning::Counter;
        }
        let incompatible = metric
            .resolve(&std::collections::BTreeMap::from([(metric.clone(), definition)]))
            .unwrap();
        assert!(matches!(
            compare(&baseline, &sample(incompatible, vec![1000.0; 5])).unwrap(),
            Verdict::Inconclusive(reason) if reason.contains("cannot be compared")
        ));
    }
}

#[test]
fn paired_higher_is_better_time_metric_distinguishes_pass_from_regression() {
    use acacia_bench::registry::{Direction, Meaning, MetricDefinition, MetricTable};
    let id = Metric::from("throughput-window");
    let definition = MetricDefinition {
        unit: "ns".into(),
        meaning: Meaning::Time,
        scale: 1.0,
        quiet: true,
        paired: true,
        noise: None,
        minimum_repeats: 5,
        direction: Direction::Higher,
        relative_threshold: 0.10,
        counter_fields: Vec::new(),
    };
    let metric = id.resolve(&MetricTable::from([(id.clone(), definition)])).unwrap();
    let baseline = sample(metric.clone(), vec![100.0; 5]);
    assert_eq!(
        compare(&baseline, &sample(metric.clone(), vec![95.0; 5])).unwrap(),
        Verdict::Pass
    );
    assert_eq!(
        compare(&baseline, &sample(metric, vec![80.0; 5])).unwrap(),
        Verdict::Regression
    );
}

#[test]
fn a_value_line_reports_the_median_the_extremes_and_the_repeat_count() {
    let metric = crate::test_support::metric("instructions");
    assert_eq!(
        value_line(&sample(metric.clone(), vec![30.0, 10.0, 50.0, 20.0, 40.0])).as_deref(),
        Some("VALUE case (instructions) median=30 min=10 max=50 n=5")
    );
    assert_eq!(
        value_line(&sample(metric.clone(), vec![7.5])).as_deref(),
        Some("VALUE case (instructions) median=7.5 min=7.5 max=7.5 n=1")
    );
    assert_eq!(value_line(&sample(metric, Vec::new())), None);
}

#[test]
fn movement_reports_the_reference_median_and_the_signed_change() {
    let metric = crate::test_support::metric("instructions");
    let current = sample(metric.clone(), vec![110.0, 130.0, 120.0]);
    assert_eq!(movement(None, &current), " current=120");
    assert_eq!(
        movement(Some(&sample(metric.clone(), Vec::new())), &current),
        " current=120"
    );
    assert_eq!(
        movement(Some(&sample(metric.clone(), vec![100.0, 90.0, 110.0])), &current),
        " baseline=100 current=120 change=+20.00%"
    );
    assert_eq!(
        movement(Some(&sample(metric.clone(), vec![150.0])), &current),
        " baseline=150 current=120 change=-20.00%"
    );
    assert_eq!(
        movement(Some(&sample(metric.clone(), vec![0.0])), &current),
        " baseline=0 current=120"
    );
    assert_eq!(movement(Some(&current), &sample(metric, Vec::new())), "");
}

#[test]
fn movement_scales_the_reference_to_the_current_metric() {
    let nanoseconds = crate::test_support::metric("nanoseconds");
    let mut definition = nanoseconds.definition().unwrap().clone();
    definition.scale = 1000.0;
    definition.unit = "us".into();
    let microseconds = nanoseconds
        .resolve(&std::collections::BTreeMap::from([(nanoseconds.clone(), definition)]))
        .unwrap();
    assert_eq!(
        movement(
            Some(&sample(nanoseconds.clone(), vec![2000.0])),
            &sample(microseconds.clone(), vec![3.0])
        ),
        " baseline=2 current=3 change=+50.00%"
    );
    assert_eq!(
        movement(
            Some(&sample(microseconds, vec![2.0])),
            &sample(nanoseconds, vec![3000.0])
        ),
        " baseline=2000 current=3000 change=+50.00%"
    );
}
