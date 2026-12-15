use super::*;

#[test]
fn custom_metrics_round_trip_as_string_ids() {
    let metric: Metric = serde_json::from_str("\"triangles-per-frame\"").unwrap();
    assert_eq!(metric, Metric::from("triangles-per-frame"));
    assert_eq!(metric.as_str(), "triangles-per-frame");
    assert_eq!(format!("{metric}"), "triangles-per-frame");
    assert_eq!(format!("{metric:?}"), "triangles-per-frame");
    assert_eq!(serde_json::to_string(&metric).unwrap(), "\"triangles-per-frame\"");
    assert_eq!(Metric::default(), Metric::Instructions);
    assert!(metric.definition().is_none());
    assert!(metric.threshold().is_nan());
}

#[test]
fn metric_definitions_and_thresholds_come_from_data() {
    let metrics: MetricTable = toml::from_str(
        r#"
[triangles-per-frame]
unit = "triangles"
direction = "higher"
relative_threshold = 0.025
[latency]
unit = "ns"
meaning = "time"
scale = 1.0
quiet = true
paired = true
noise = 0.03
minimum_repeats = 7
direction = "lower"
relative_threshold = 0.15
"#,
    )
    .unwrap();
    let throughput = &metrics[&Metric::from("triangles-per-frame")];
    throughput.validate().unwrap();
    assert_eq!(throughput.direction, Direction::Higher);
    assert_eq!(throughput.relative_threshold, 0.025);
    assert!(!throughput.time());
    assert_eq!(throughput.meaning, Meaning::Counter);
    assert_eq!(throughput.scale, 1.0);
    assert!(!throughput.quiet);
    assert!(!throughput.paired);
    assert_eq!(throughput.noise, None);
    assert_eq!(throughput.minimum_repeats, 1);
    assert!(throughput.counter_fields.is_empty());
    let latency = &metrics[&Metric::from("latency")];
    latency.validate().unwrap();
    assert_eq!(latency.direction, Direction::Lower);
    assert_eq!(latency.relative_threshold, 0.15);
    assert!(latency.time());
    assert!(latency.quiet);
    assert!(latency.paired);
    assert_eq!(latency.noise, Some(0.03));
    assert_eq!(latency.minimum_repeats, 7);
    let encoded = toml::to_string(&metrics).unwrap();
    let decoded: MetricTable = toml::from_str(&encoded).unwrap();
    assert_eq!(metrics, decoded);

    let resolved = Metric::from("triangles-per-frame").resolve(&metrics).unwrap();
    assert_eq!(resolved.threshold(), 0.025);
    assert_eq!(resolved.unit(), Some("triangles"));
    assert_eq!(resolved.direction(), Some(Direction::Higher));
    assert!(!resolved.time());
    assert_eq!(resolved, Metric::from("triangles-per-frame"));
    let persisted = serde_json::to_string(&resolved).unwrap();
    let restored: Metric = serde_json::from_str(&persisted).unwrap();
    assert_eq!(restored, resolved);
    assert_eq!(restored.definition(), resolved.definition());
    assert!(matches!(
        Metric::from("unknown").resolve(&metrics).unwrap_err(),
        MetricError::UnknownMetric { metric } if metric == "unknown"
    ));
}

#[test]
fn metric_definitions_reject_invalid_thresholds_and_units() {
    for threshold in [-0.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let definition = MetricDefinition {
            unit: "bytes".into(),
            direction: Direction::Lower,
            relative_threshold: threshold,
            ..Default::default()
        };
        assert!(matches!(
            definition.validate().unwrap_err(),
            MetricError::InvalidRelativeThreshold
        ));
    }
    for unit in ["", " ", "ns\n"] {
        let definition = MetricDefinition {
            unit: unit.into(),
            direction: Direction::Lower,
            relative_threshold: 0.0,
            ..Default::default()
        };
        assert!(matches!(definition.validate().unwrap_err(), MetricError::InvalidUnit));
    }
}

#[test]
fn metric_definitions_reject_unknown_fields_and_directions() {
    for definition in [
        "unit='ns'\ndirection='lower'\nrelative_threshold=0.1\nsurprise=true\n",
        "unit='ns'\ndirection='sideways'\nrelative_threshold=0.1\n",
    ] {
        assert!(toml::from_str::<MetricDefinition>(definition).is_err());
    }
}

#[test]
fn adding_a_millisecond_metric_requires_only_its_toml_policy() {
    let metrics: MetricTable = toml::from_str(
        r#"
[latency-ms]
unit = "ms"
meaning = "time"
scale = 1000000.0
quiet = true
paired = true
noise = 0.04
minimum_repeats = 9
direction = "lower"
relative_threshold = 0.12
[event-counter]
unit = "ns"
direction = "higher"
relative_threshold = 0.02
counter_fields = ["events", "retries"]
[cpu-work]
unit = "operations"
meaning = "instructions"
direction = "lower"
relative_threshold = 0.05
noise = 0.01
"#,
    )
    .unwrap();
    let latency = Metric::from("latency-ms").resolve(&metrics).unwrap();
    assert_eq!(latency.unit(), Some("ms"));
    assert!(latency.time());
    assert!(latency.quiet());
    assert!(latency.paired());
    assert!(!latency.instructions());
    assert_eq!(latency.scale(), 1_000_000.0);
    assert_eq!(latency.threshold(), 0.12);
    let definition = latency.definition().unwrap();
    assert_eq!(definition.minimum_repeats, 9);
    assert_eq!(definition.noise, Some(0.04));

    let counter = Metric::from("event-counter").resolve(&metrics).unwrap();
    assert!(!counter.time());
    assert!(!counter.quiet());
    assert!(!counter.paired());
    assert_eq!(counter.definition().unwrap().counter_fields, ["events", "retries"]);

    let instructions = Metric::from("cpu-work").resolve(&metrics).unwrap();
    assert!(instructions.instructions());
    assert_eq!(instructions.unit(), Some("operations"));
    assert_eq!(instructions.definition().unwrap().noise, Some(0.01));
}

#[test]
fn metric_policy_rejects_invalid_scale_noise_and_repetition() {
    for scale in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let definition = MetricDefinition {
            unit: "ms".into(),
            scale,
            ..Default::default()
        };
        assert!(matches!(
            definition.validate().unwrap_err(),
            MetricError::InvalidScale
        ));
    }
    for noise in [-0.01, f64::NAN, f64::INFINITY] {
        let definition = MetricDefinition {
            unit: "instructions".into(),
            noise: Some(noise),
            ..Default::default()
        };
        assert!(matches!(
            definition.validate().unwrap_err(),
            MetricError::InvalidNoise
        ));
    }
    for (paired, minimum_repeats) in [(false, 0), (true, 1), (true, 4)] {
        let definition = MetricDefinition {
            unit: "ms".into(),
            paired,
            minimum_repeats,
            ..Default::default()
        };
        assert!(matches!(
            definition.validate().unwrap_err(),
            MetricError::InvalidMinimumRepeats
        ));
    }
    for counter_fields in [vec!["".into()], vec!["bytes".into(), "bytes".into()]] {
        let definition = MetricDefinition {
            unit: "bytes".into(),
            counter_fields,
            ..Default::default()
        };
        assert!(matches!(
            definition.validate().unwrap_err(),
            MetricError::InvalidCounterFields
        ));
    }
}
