use super::*;

fn target(runner: Runner) -> BenchmarkTarget {
    let mut registry = crate::test_support::registry(
        r#"
schema_version = 1
sets = ["fixture-set"]
[[targets]]
id = "fixture-target"
sets = ["fixture-set"]
runner = "command"
metric = "nanoseconds"
cases = ["fixture.case"]
command = ["python3", "{output}/workload.py"]
source = "workload.py"
"#,
    )
    .unwrap();
    let mut target = registry.targets.pop_first().unwrap().1;
    target.runner = runner;
    target
}

fn check(runner: Runner, source: &str) -> Result<(), String> {
    let directory = tempfile::tempdir().unwrap();
    let extension = if runner == Runner::Command {
        "py"
    } else {
        "rs"
    };
    let entry = directory.path().join(format!("main.{extension}"));
    fs::write(&entry, source).unwrap();
    validate(directory.path(), &target(runner), &entry, directory.path())
}

const EXAMPLE: &str = r#"
fn main() {
    acacia_benchmark_support::set_case("fixture.case");
    acacia_benchmark_support::record_measurement("nanoseconds", 1.0);
}
"#;

const CALLGRIND: &str = r#"
fn workload(c: &mut criterion::Criterion<acacia_benchmark_support::Instructions>) {
    let mut group = c.benchmark_group("case");
    group.bench_function("operation", |b| b.iter(|| 42));
}
acacia_benchmark_support::instruction_group!(benches, workload);
criterion::criterion_main!(benches);
"#;

const COUNTER: &str = r#"
fn main() {
    println!("{{\"case\":\"operation\",\"size\":1,\"allocations\":0,\"allocated_bytes\":0}}");
}
"#;

const COMMAND: &str = r#"
import json
import os
with open(os.environ["ACACIA_BENCH_OUTPUT"], "a") as output:
    output.write(json.dumps({"case": "fixture.case", "metric": "nanoseconds", "value": 1}) + "\n")
"#;

#[test]
fn runner_sources_require_their_actual_output_protocol() {
    for (runner, source) in [
        (Runner::CargoCallgrind, CALLGRIND),
        (Runner::CargoCounter, COUNTER),
        (Runner::CargoExample, EXAMPLE),
        (Runner::Command, COMMAND),
    ] {
        check(runner, source).unwrap_or_else(|error| panic!("{runner}: {error}"));
        let error = check(runner, "fn main() {}").unwrap_err();
        assert!(error.contains("fixture-target"), "{runner}: {error}");
        assert!(
            error.contains("harness") || error.contains("protocol"),
            "{runner}: {error}"
        );
    }
}

#[test]
fn native_runners_reject_missing_entrypoints_even_with_measurement_code() {
    for (runner, source) in [
        (
            Runner::CargoCallgrind,
            CALLGRIND.replace("criterion::criterion_main!(benches);", ""),
        ),
        (
            Runner::CargoCounter,
            COUNTER.replace("fn main()", "fn report()"),
        ),
        (
            Runner::CargoExample,
            EXAMPLE.replace("fn main()", "fn measure()"),
        ),
    ] {
        let error = check(runner, &source).unwrap_err();
        assert!(error.contains("fixture-target"), "{runner}: {error}");
    }
}

#[test]
fn command_source_cannot_be_empty_or_missing() {
    let error = check(Runner::Command, "").unwrap_err();
    assert!(error.contains("measurement protocol"), "{error}");
    let directory = tempfile::tempdir().unwrap();
    let entry = directory.path().join("missing.py");
    let error = validate(
        directory.path(),
        &target(Runner::Command),
        &entry,
        directory.path(),
    )
    .unwrap_err();
    assert!(error.contains("missing.py"), "{error}");
}

#[test]
fn static_cases_and_metrics_must_match_the_workload() {
    let error = check(
        Runner::CargoExample,
        &EXAMPLE.replace("fixture.case", "fixture.other"),
    )
    .unwrap_err();
    assert!(
        error.contains("does not declare registered case fixture.case"),
        "{error}"
    );
    let error = check(
        Runner::CargoExample,
        &EXAMPLE.replace("nanoseconds", "bytes"),
    )
    .unwrap_err();
    assert!(
        error.contains("does not emit registered metric nanoseconds"),
        "{error}"
    );
}

#[test]
fn an_output_environment_marker_does_not_bypass_rust_source_checks() {
    let marker = r#"let _protocol = ("ACACIA_BENCH_OUTPUT", "case", "metric", "value");"#;
    let source = EXAMPLE
        .replace("fixture.case", "fixture.other")
        .replace("fn main() {", &format!("fn main() {{ {marker}"));
    let error = check(Runner::CargoExample, &source).unwrap_err();
    assert!(error.contains("registered case fixture.case"), "{error}");

    let source = EXAMPLE
        .replace("nanoseconds", "bytes")
        .replace("fn main() {", &format!("fn main() {{ {marker}"));
    let error = check(Runner::CargoExample, &source).unwrap_err();
    assert!(error.contains("registered metric nanoseconds"), "{error}");
}

#[test]
fn rust_json_measurement_objects_are_cross_checked_without_a_support_wrapper() {
    let source = r#"
fn main() {
    let record = serde_json::json!({
        "case": "fixture.case", "metric": "nanoseconds", "value": 1.0
    });
    println!("{record}");
}
"#;
    check(Runner::CargoExample, source).unwrap();
    for (changed, expected) in [
        (
            source.replace("fixture.case", "fixture.other"),
            "registered case fixture.case",
        ),
        (
            source.replace("nanoseconds", "bytes"),
            "registered metric nanoseconds",
        ),
    ] {
        let error = check(Runner::CargoExample, &changed).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn rust_json_measurement_objects_can_have_dynamic_case_and_metric_expressions() {
    let source = r#"
fn main() {
    let case = "fixture.case";
    let metric = "nanoseconds";
    let record = json!({"case": case, "metric": metric, "value": 1.0});
    println!("{record}");
}
"#;
    check(Runner::CargoExample, source).unwrap();
}

#[test]
fn nested_json_fields_are_not_a_measurement_object() {
    let source = r#"
fn main() {
    let record = serde_json::json!({"nested": {
        "case": "fixture.case", "metric": "nanoseconds", "value": 1.0
    }});
    println!("{record}");
}
"#;
    let error = check(Runner::CargoExample, source).unwrap_err();
    assert!(error.contains("measurement protocol"), "{error}");
}

#[test]
fn static_command_outputs_are_checked_against_registered_cases_and_metrics() {
    for (source, expected) in [
        (
            COMMAND.replace("fixture.case", "fixture.other"),
            "registered case fixture.case",
        ),
        (
            COMMAND.replace("nanoseconds", "bytes"),
            "registered metric nanoseconds",
        ),
    ] {
        let error = check(Runner::Command, &source).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn a_bound_on_an_unknown_static_subcase_is_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let entry = directory.path().join("main.rs");
    fs::write(&entry, EXAMPLE).unwrap();
    let mut target = target(Runner::CargoExample);
    target.bounds.push(acacia_bench::registry::MetricBounds {
        case: "fixture.case.unknown".into(),
        metric: target.metric.clone(),
        minimum: None,
        maximum: Some(1.0),
    });
    let error = validate(directory.path(), &target, &entry, directory.path()).unwrap_err();
    assert!(
        error.contains("registered case fixture.case.unknown"),
        "{error}"
    );
}

#[test]
fn callgrind_group_must_match_the_registered_group() {
    let error = check(
        Runner::CargoCallgrind,
        &CALLGRIND.replace("\"case\"", "\"other\""),
    )
    .unwrap_err();
    assert!(
        error.contains("registered Callgrind benchmark group"),
        "{error}"
    );
}

#[test]
fn counter_report_requires_all_allocation_protocol_fields() {
    let source = COUNTER.replace("allocated_bytes", "unrelated");
    let error = check(Runner::CargoCounter, &source).unwrap_err();
    assert!(error.contains("allocation-counter protocol"), "{error}");
}

#[test]
fn manual_instruction_workloads_have_an_entry_and_measurement_contract() {
    let source = r#"
fn main() {
    acacia_benchmark_support::Instructions.start();
    acacia_benchmark_support::set_case("fixture.case");
    acacia_benchmark_support::record_measurement("bytes", 1.0);
}
"#;
    check(Runner::CargoCallgrind, source).unwrap();
    let error = check(
        Runner::CargoCallgrind,
        &source.replace("Instructions.start();", "Instructions;"),
    )
    .unwrap_err();
    assert!(error.contains("instruction-count harness"), "{error}");
}

#[test]
fn example_measurements_can_be_implemented_in_an_authored_module() {
    let directory = tempfile::tempdir().unwrap();
    let entry = directory.path().join("main.rs");
    fs::write(&entry, "mod workload; fn main() { workload::measure(); }").unwrap();
    fs::write(
        directory.path().join("workload.rs"),
        EXAMPLE.replace("fn main", "pub fn measure"),
    )
    .unwrap();
    validate(
        directory.path(),
        &target(Runner::CargoExample),
        &entry,
        directory.path(),
    )
    .unwrap();
}

#[test]
fn example_measurements_can_be_delegated_to_its_package_library() {
    let directory = tempfile::tempdir().unwrap();
    fs::create_dir(directory.path().join("src")).unwrap();
    fs::write(
        directory.path().join("Cargo.toml"),
        "[package]\nname = \"fixture\"\n",
    )
    .unwrap();
    fs::write(directory.path().join("src/lib.rs"), "pub mod workload;").unwrap();
    fs::write(
        directory.path().join("src/workload.rs"),
        EXAMPLE.replace("fn main", "pub fn measure"),
    )
    .unwrap();
    let entry = directory.path().join("main.rs");
    fs::write(&entry, "fn main() { fixture::workload::measure(); }").unwrap();
    let mut target = target(Runner::CargoExample);
    target.package = Some("fixture".into());
    validate(directory.path(), &target, &entry, directory.path()).unwrap();
}

#[test]
fn example_drivers_can_forward_to_an_authored_script() {
    let directory = tempfile::tempdir().unwrap();
    let entry = directory.path().join("main.rs");
    fs::write(&entry, "fn main() { std::process::Command::new(\"python3\").arg(\"driver.py\").status().unwrap(); }").unwrap();
    fs::write(directory.path().join("driver.py"), COMMAND).unwrap();
    validate(
        directory.path(),
        &target(Runner::CargoExample),
        &entry,
        directory.path(),
    )
    .unwrap();
}
