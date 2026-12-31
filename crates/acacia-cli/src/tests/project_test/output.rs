use acacia_test::{SourceLocation, TestLanguage, TestOptions, TestResult, TestStatus};

use super::*;
use acacia_test::{FailureKind, TestDescriptor, TestEvent};

fn descriptor(id: &str, tags: &[&str]) -> TestDescriptor {
    TestDescriptor {
        id: id.to_owned(),
        name: "player movement".to_owned(),
        language: TestLanguage::Rust,
        source: SourceLocation {
            file: "tests/movement.rs".to_owned(),
            line: 12,
        },
        options: TestOptions {
            tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
            ..TestOptions::default()
        },
        covers: Vec::new(),
        parameters: Vec::new(),
    }
}

fn report(status: TestStatus) -> TestRunReport {
    TestRunReport {
        run_id: "fixture-run".to_owned(),
        discovered: 3,
        artifact_root: "artifacts/fixture-run".into(),
        contract_coverage: None,
        results: vec![TestResult {
            descriptor: descriptor("movement::walk", &["input"]),
            status,
            frames: 5,
            fixed_ticks: 3,
            elapsed_ms: 40,
            failures: if status == TestStatus::Failed {
                vec![TestFailure::assertion("expected x < 3, actual x = 4")]
            } else {
                Vec::new()
            },
            observations: Vec::new(),
            measurements: Vec::new(),
            artifacts: Vec::new(),
            logs: Vec::new(),
        }],
    }
}

#[test]
fn machine_discovery_outputs_round_trip_without_human_text() {
    let tests = vec![descriptor("movement::walk", &["smoke"]), descriptor("camera::pan", &[])];
    let mut json = Vec::new();
    output::list(&mut json, OutputFormat::Json, &tests).unwrap();
    assert_eq!(serde_json::from_slice::<Vec<TestDescriptor>>(&json).unwrap(), tests);
    let mut jsonl = Vec::new();
    output::list(&mut jsonl, OutputFormat::Jsonl, &tests).unwrap();
    let decoded = String::from_utf8(jsonl)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<TestDescriptor>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(decoded, tests);
}

#[test]
fn a_list_shows_the_plan_and_the_instance_of_a_test_that_has_them() {
    let mut planned = descriptor("duel::joins", &["net", "smoke"]);
    planned.options.plan = "duel".to_owned();
    planned.options.instance = "client".to_owned();
    let tests = [descriptor("movement::walk", &["smoke"]), planned];
    let mut human = Vec::new();
    output::list(&mut human, OutputFormat::Human, &tests).unwrap();
    assert_eq!(
        String::from_utf8(human).unwrap(),
        "movement::walk\tplayer movement\tRust\tsmoke\n\
         duel::joins\tplayer movement\tRust\tnet,smoke\tplan duel, instance client\n\
         2 tests\n"
    );
    let mut json = Vec::new();
    output::list(&mut json, OutputFormat::Json, &tests).unwrap();
    let listed: serde_json::Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(listed[1]["options"]["plan"], "duel");
    assert_eq!(listed[1]["options"]["instance"], "client");
}

#[test]
fn jsonl_preserves_shared_event_order_and_terminal_failure() {
    let events = [
        TestEvent::RunStarted {
            run_id: "fixture-run".to_owned(),
        },
        TestEvent::Started {
            id: "movement::walk".to_owned(),
        },
        TestEvent::RunFailed {
            run_id: "fixture-run".to_owned(),
            failure: TestFailure::new(FailureKind::Infrastructure, "worker exited"),
        },
    ];
    let mut bytes = Vec::new();
    for event in &events {
        output::event(&mut bytes, OutputFormat::Jsonl, event).unwrap();
    }
    let decoded = String::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<TestEvent>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(decoded, events);
}

#[test]
fn a_failed_run_prints_its_report_and_returns_a_failing_exit_outcome() {
    let report = report(TestStatus::Failed);
    let mut output = Vec::new();
    output::report(&mut output, OutputFormat::Json, &report).unwrap();
    let result = require_success(&report);
    assert!(matches!(
        result,
        Err(CliError::ProjectTestsFailed {
            passed: 0,
            total: 1,
            ..
        })
    ));
    let printed: TestRunReport = serde_json::from_slice(&output).unwrap();
    assert_eq!(printed.results, report.results);
}

#[test]
fn only_a_nonempty_successful_run_returns_success() {
    assert!(require_success(&report(TestStatus::Passed)).is_ok());
    assert!(matches!(
        require_success(&report(TestStatus::Failed)),
        Err(CliError::ProjectTestsFailed {
            passed: 0,
            total: 1,
            ..
        })
    ));
    assert!(matches!(
        require_success(&report(TestStatus::Canceled)),
        Err(CliError::ProjectTestsFailed {
            passed: 0,
            total: 1,
            ..
        })
    ));
    let mut empty = report(TestStatus::Passed);
    empty.results.clear();
    assert!(matches!(
        require_success(&empty),
        Err(CliError::ProjectTestsFailed {
            passed: 0,
            total: 0,
            ..
        })
    ));
}

#[test]
fn human_failures_include_source_and_clock_counts() {
    let report = report(TestStatus::Failed);
    let mut bytes = Vec::new();
    output::event(
        &mut bytes,
        OutputFormat::Human,
        &TestEvent::Finished {
            result: report.results[0].clone(),
        },
    )
    .unwrap();
    output::report(&mut bytes, OutputFormat::Human, &report).unwrap();
    let output = String::from_utf8(bytes).unwrap();
    assert!(output.contains("FAIL movement::walk (5 frames, 3 fixed ticks, 40 ms)"));
    assert!(output.contains("expected x < 3, actual x = 4"));
    let source = report.results[0].failures[0].source.as_ref().unwrap();
    assert!(output.contains(&format!("at {}:{}", source.file, source.line)));
    assert!(output.contains("1 selected from 3 discovered"));
}

#[test]
fn canceled_status_cannot_hide_a_cleanup_failure_in_human_output() {
    let mut result = report(TestStatus::Canceled).results.remove(0);
    result
        .failures
        .push(TestFailure::new(FailureKind::Teardown, "cleanup failed"));
    let mut bytes = Vec::new();
    output::event(&mut bytes, OutputFormat::Human, &TestEvent::Finished { result }).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.starts_with("FAIL movement::walk"));
    assert!(text.contains("cleanup failed"));
}

#[test]
fn human_output_renders_measurements_with_optional_managed_bytes() {
    let mut result = report(TestStatus::Passed).results.remove(0);
    result.measurements.push(acacia_test::Measurement {
        name: "walk.frame".into(),
        sample_frames: 30,
        median_frame_ms: 4.5,
        p95_frame_ms: 6.25,
        min_frame_ms: 3.0,
        max_frame_ms: 7.0,
        allocations_per_frame: Some(2),
        allocated_bytes_per_frame: Some(256),
        peak_rss_growth_bytes: Some(16_777_216),
        managed_allocated_bytes_per_frame: Some(512),
    });
    let mut bytes = Vec::new();
    output::event(&mut bytes, OutputFormat::Human, &TestEvent::Finished { result }).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert!(
        text.contains("measure walk.frame: median 4.50 ms, p95 6.25 ms"),
        "{text}"
    );
    assert!(text.contains("2 allocs/frame (256 B/frame)"), "{text}");
    assert!(text.contains("peak RSS growth 16777216 B"), "{text}");
    assert!(text.contains("managed 512 B/frame"), "{text}");
}

#[test]
fn pre_run_failures_produce_a_structured_error_and_failing_outcome() {
    let failure = TestFailure::new(FailureKind::Setup, "fixture is unavailable");
    for format in [OutputFormat::Json, OutputFormat::Jsonl] {
        let mut bytes = Vec::new();
        let error = report_failure(&mut bytes, format, failure.clone());
        assert!(matches!(
            error,
            CliError::ProjectTest(ref inner) if inner.as_ref() == &failure
        ));
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let decoded: TestFailure = serde_json::from_value(value["error"].clone()).unwrap();
        assert_eq!(decoded, failure);
    }
}
