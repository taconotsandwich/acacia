use super::*;
use serde_json::json;

fn descriptor() -> TestDescriptor {
    serde_json::from_value(json!({
        "id": "movement::walk", "name": "walk", "language": "rust",
        "source": { "file": "tests/movement.rs", "line": 12 }
    }))
    .unwrap()
}

#[test]
fn discovery_metadata_defaults_to_a_bounded_headless_application() {
    let test = descriptor();
    test.validate().unwrap();
    assert_eq!(test.options.host, TestHost::App);
    assert_eq!(test.options.presentation, TestPresentation::Headless);
    assert_eq!(test.options.frame_delta, 1.0 / 60.0);
    assert_eq!(test.options.fixed_delta, None);
    assert_eq!(test.options.plan, "");
    assert_eq!(test.options.instance, "");
    assert!(test.options.max_frames > 0 && test.options.timeout_milliseconds > 0);
    assert_eq!(test.options.max_instances, 8);
    assert!(test.parameters.is_empty());
    assert!(serde_json::from_value::<TestOptions>(json!({"unknown_option": 1})).is_err());
}

#[test]
fn non_finite_parameters_arrive_as_the_named_literals_the_managed_writer_emits() {
    let test: TestDescriptor = serde_json::from_value(json!({
        "id": "math::edge", "name": "edge", "language": "csharp",
        "source": { "file": "tests/Math.cs", "line": 3 },
        "parameters": ["NaN", "Infinity", "-Infinity", 1.5]
    }))
    .unwrap();
    test.validate().unwrap();
    assert_eq!(
        test.parameters,
        [json!("NaN"), json!("Infinity"), json!("-Infinity"), json!(1.5)]
    );
    let encoded = serde_json::to_value(&test).unwrap();
    assert_eq!(serde_json::from_value::<TestDescriptor>(encoded).unwrap(), test);
}

#[test]
fn invalid_clock_and_budget_metadata_is_rejected_before_execution() {
    for delta in [0.0, -1.0, f32::NAN, f32::INFINITY, 0.2] {
        let mut test = descriptor();
        test.options.frame_delta = delta;
        assert!(matches!(
            test.validate(),
            Err(TestDescriptorError::InvalidOptions {
                source: TestOptionsError::InvalidDelta {
                    field: "frame_delta",
                    ..
                },
                ..
            })
        ));
        test.options.frame_delta = 0.01;
        test.options.fixed_delta = Some(delta);
        assert!(matches!(
            test.validate(),
            Err(TestDescriptorError::InvalidOptions {
                source: TestOptionsError::InvalidDelta {
                    field: "fixed_delta",
                    ..
                },
                ..
            })
        ));
    }
    let mut test = descriptor();
    test.options.max_frames = 0;
    assert!(matches!(
        test.validate(),
        Err(TestDescriptorError::InvalidOptions {
            source: TestOptionsError::ZeroBudget { max_frames: 0, .. },
            ..
        })
    ));
    test.options = TestOptions::default();
    test.options.timeout_milliseconds = 0;
    assert!(matches!(
        test.validate(),
        Err(TestDescriptorError::InvalidOptions {
            source: TestOptionsError::ZeroBudget {
                timeout_milliseconds: 0,
                ..
            },
            ..
        })
    ));
    test.options = TestOptions::default();
    test.id = " ".into();
    assert_eq!(test.validate(), Err(TestDescriptorError::EmptyIdentity));
}

#[test]
fn a_test_names_a_plan_and_its_instance_together_or_neither() {
    let mut test = descriptor();
    test.options.plan = "duel".into();
    test.options.instance = "client".into();
    test.validate().unwrap();
    let encoded = serde_json::to_value(&test).unwrap();
    assert_eq!(encoded["options"]["plan"], "duel");
    assert_eq!(encoded["options"]["instance"], "client");
    assert_eq!(serde_json::from_value::<TestDescriptor>(encoded).unwrap(), test);

    for (plan, instance) in [("duel", ""), ("", "client")] {
        test.options.plan = plan.into();
        test.options.instance = instance.into();
        let error = test.validate().unwrap_err();
        assert_eq!(
            error,
            TestDescriptorError::InvalidOptions {
                id: "movement::walk".into(),
                source: TestOptionsError::IncompletePlan {
                    plan: plan.into(),
                    instance: instance.into(),
                },
            }
        );
        assert_eq!(
            error.to_string(),
            format!(
                "movement::walk: a test takes the place of one game of a plan: set both `plan` and `instance`, or \
                 neither (plan `{plan}`, instance `{instance}`)"
            )
        );
    }
}

#[test]
fn result_round_trip_preserves_failure_locations_and_rejects_a_false_pass() {
    let mut failure = TestFailure::assertion("position differs");
    failure.expected = Some(Box::new(json!([1, 2])));
    failure.actual = Some(Box::new(json!([1, 3])));
    assert_eq!(failure.expected().as_deref(), Some("[1,2]"));
    assert_eq!(failure.actual().as_deref(), Some("[1,3]"));
    failure.frame = Some(7);
    failure.fixed_tick = Some(4);
    assert_eq!(failure.source.as_ref().unwrap().file, file!());
    let result = TestResult {
        descriptor: descriptor(),
        status: TestStatus::Passed,
        frames: 7,
        fixed_ticks: 4,
        elapsed_ms: 3,
        failures: vec![failure],
        observations: vec![Observation {
            name: "position".into(),
            value: json!([1, 3]),
            frame: 7,
            fixed_tick: 4,
        }],
        measurements: vec![Measurement {
            name: "walk.frame".into(),
            sample_frames: 60,
            median_frame_ms: 4.5,
            p95_frame_ms: 6.2,
            min_frame_ms: 3.1,
            max_frame_ms: 7.0,
            allocations_per_frame: Some(2),
            allocated_bytes_per_frame: Some(256),
            peak_rss_growth_bytes: Some(16_777_216),
            managed_allocated_bytes_per_frame: Some(128),
        }],
        artifacts: vec!["position.json".into()],
        logs: vec![TestLog {
            frame: 7,
            level: "info".into(),
            message: "moved".into(),
        }],
    };
    assert!(!result.passed());
    let event = TestEvent::Finished { result };
    let encoded = serde_json::to_value(&event).unwrap();
    assert_eq!(encoded["event"], "finished");
    let decoded: TestEvent = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded, event);
}
