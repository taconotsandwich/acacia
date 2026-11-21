use super::*;

#[test]
fn custom_metrics_round_trip_as_string_ids() {
    let metric: Metric = serde_json::from_str("\"triangles-per-frame\"").unwrap();
    assert_eq!(metric, Metric::from("triangles-per-frame"));
    assert_eq!(metric.as_str(), "triangles-per-frame");
    assert_eq!(format!("{metric}"), "triangles-per-frame");
    assert_eq!(format!("{metric:?}"), "triangles-per-frame");
    assert_eq!(
        serde_json::to_string(&metric).unwrap(),
        "\"triangles-per-frame\""
    );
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
    let latency = &metrics[&Metric::from("latency")];
    latency.validate().unwrap();
    assert_eq!(latency.direction, Direction::Lower);
    assert_eq!(latency.relative_threshold, 0.15);
    assert!(latency.time());
    let encoded = toml::to_string(&metrics).unwrap();
    let decoded: MetricTable = toml::from_str(&encoded).unwrap();
    assert_eq!(metrics, decoded);

    let resolved = Metric::from("triangles-per-frame")
        .resolve(&metrics)
        .unwrap();
    assert_eq!(resolved.threshold(), 0.025);
    assert_eq!(resolved.unit(), Some("triangles"));
    assert_eq!(resolved.direction(), Some(Direction::Higher));
    assert!(!resolved.time());
    assert_eq!(resolved, Metric::from("triangles-per-frame"));
    let persisted = serde_json::to_string(&resolved).unwrap();
    let restored: Metric = serde_json::from_str(&persisted).unwrap();
    assert_eq!(restored, resolved);
    assert_eq!(restored.definition(), resolved.definition());
    assert!(
        Metric::from("unknown")
            .resolve(&metrics)
            .unwrap_err()
            .contains("unknown")
    );
}

#[test]
fn metric_definitions_reject_invalid_thresholds_and_units() {
    for threshold in [-0.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let definition = MetricDefinition {
            unit: "bytes".into(),
            direction: Direction::Lower,
            relative_threshold: threshold,
        };
        assert!(
            definition
                .validate()
                .unwrap_err()
                .contains("relative_threshold")
        );
    }
    for unit in ["", " ", "ns\n"] {
        let definition = MetricDefinition {
            unit: unit.into(),
            direction: Direction::Lower,
            relative_threshold: 0.0,
        };
        assert!(definition.validate().unwrap_err().contains("unit"));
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
