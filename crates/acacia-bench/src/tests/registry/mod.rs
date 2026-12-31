use super::*;

#[test]
fn fixture_validation_requires_all_four_nonempty_fields() {
    let template = |build: &str, output: &str, destination: &str, environment: &str| {
        format!(
            r#"
schema_version = {BENCHMARK_MANIFEST_SCHEMA}
sets = []
targets = []

[fixtures.helper]
build = {build}
output = "{output}"
destination = "{destination}"
environment = "{environment}"
"#
        )
    };

    let valid = template("[\"fixture\", \"helper\"]", "target/helper", "helper", "HELPER_BIN");
    BenchmarkRegistry::parse(&valid).unwrap();

    for (name, text) in [
        ("build", template("[]", "target/helper", "helper", "HELPER_BIN")),
        (
            "output",
            template("[\"fixture\", \"helper\"]", "", "helper", "HELPER_BIN"),
        ),
        (
            "destination",
            template("[\"fixture\", \"helper\"]", "target/helper", "", "HELPER_BIN"),
        ),
        (
            "environment",
            template("[\"fixture\", \"helper\"]", "target/helper", "helper", ""),
        ),
    ] {
        let error = BenchmarkRegistry::parse(&text).unwrap_err();
        assert!(
            matches!(&error, RegistryError::IncompleteFixture { id } if id == "helper"),
            "{name}: {error}"
        );
    }
}

#[test]
fn capability_environment_format_requires_environment() {
    let invalid = format!(
        r#"
schema_version = {BENCHMARK_MANIFEST_SCHEMA}
sets = []
targets = []

[capabilities.android-emu]
environment_format = "android-emulator-serial"
"#
    );
    let error = BenchmarkRegistry::parse(&invalid).unwrap_err();
    assert!(
        matches!(
            &error,
            RegistryError::EnvironmentFormatRequiresEnvironment { capability } if capability == "android-emu"
        ),
        "{error}"
    );

    let valid = format!(
        r#"
schema_version = {BENCHMARK_MANIFEST_SCHEMA}
sets = []
targets = []

[capabilities.android-emu]
environment = "ACACIA_BENCH_ANDROID_SERIAL"
environment_format = "android-emulator-serial"
"#
    );
    let parsed = BenchmarkRegistry::parse(&valid).unwrap();
    assert_eq!(
        parsed.capabilities["android-emu"].environment_format,
        Some(EnvironmentFormat::AndroidEmulatorSerial)
    );
}

#[test]
fn project_test_runner_parses_at_schema_zero_and_validates_fields() {
    let valid = format!(
        r#"
schema_version = {BENCHMARK_MANIFEST_SCHEMA}
sets = ["perf"]

[metrics.nanoseconds]
meaning = "time"
scale = 1.0
unit = "ns"
direction = "lower"
relative_threshold = 0.1

[metrics.bytes]
meaning = "counter"
scale = 1.0
unit = "bytes"
direction = "lower"
relative_threshold = 0.05

[metrics.count]
meaning = "counter"
scale = 1.0
unit = "count"
direction = "lower"
relative_threshold = 0.0

[[targets]]
id = "scene-perf"
sets = ["perf"]
runner = "project-test"
project = "samples/sample-3d-minimal"
test_tag = "perf"
test_ids = ["perf::steady_state"]
metric = "nanoseconds"
timing_source = "workload"
cases = ["combat.steady-state"]
"#
    );
    assert_eq!(BENCHMARK_MANIFEST_SCHEMA, 0);
    let parsed = BenchmarkRegistry::parse(&valid).unwrap();
    let target = &parsed.targets["scene-perf"];
    assert_eq!(target.runner, Runner::ProjectTest);
    assert_eq!(target.project.as_deref(), Some("samples/sample-3d-minimal"));
    assert_eq!(target.test_tag.as_deref(), Some("perf"));
    assert_eq!(target.test_ids, vec!["perf::steady_state".to_owned()]);
    assert!(target.grouped());

    let invalid_missing_project = valid.replace("project = \"samples/sample-3d-minimal\"\n", "");
    assert!(matches!(
        BenchmarkRegistry::parse(&invalid_missing_project).unwrap_err(),
        RegistryError::InvalidTarget(TargetValidationError::InvalidProjectTestRunner { target_id })
            if target_id == "scene-perf"
    ));

    let invalid_package = valid.replace(
        "project = \"samples/sample-3d-minimal\"\n",
        "project = \"samples/sample-3d-minimal\"\npackage = \"acacia-test\"\n",
    );
    assert!(matches!(
        BenchmarkRegistry::parse(&invalid_package).unwrap_err(),
        RegistryError::InvalidTarget(TargetValidationError::InvalidProjectTestRunner { target_id })
            if target_id == "scene-perf"
    ));

    let invalid_empty_tag = valid.replace("test_tag = \"perf\"", "test_tag = \"   \"");
    assert!(matches!(
        BenchmarkRegistry::parse(&invalid_empty_tag).unwrap_err(),
        RegistryError::InvalidTarget(TargetValidationError::InvalidProjectTestRunner { target_id })
            if target_id == "scene-perf"
    ));

    let invalid_empty_id = valid.replace("test_ids = [\"perf::steady_state\"]", "test_ids = [\"\"]");
    assert!(matches!(
        BenchmarkRegistry::parse(&invalid_empty_id).unwrap_err(),
        RegistryError::InvalidTarget(TargetValidationError::InvalidProjectTestRunner { target_id })
            if target_id == "scene-perf"
    ));

    let invalid_instructions = format!(
        r#"
schema_version = {BENCHMARK_MANIFEST_SCHEMA}
sets = ["perf"]

[metrics.instructions]
meaning = "instructions"
scale = 1.0
unit = "instructions"
direction = "lower"
relative_threshold = 0.01

[[targets]]
id = "scene-perf"
sets = ["perf"]
runner = "project-test"
project = "samples/sample-3d-minimal"
metric = "instructions"
cases = ["combat.steady-state"]
"#
    );
    assert!(matches!(
        BenchmarkRegistry::parse(&invalid_instructions).unwrap_err(),
        RegistryError::InvalidTarget(TargetValidationError::UnsupportedMetric { target_id, .. })
            if target_id == "scene-perf"
    ));

    let invalid_non_project_runner = format!(
        r#"
schema_version = {BENCHMARK_MANIFEST_SCHEMA}
sets = ["perf"]

[metrics.count]
meaning = "counter"
scale = 1.0
unit = "count"
direction = "lower"
relative_threshold = 0.0

[[targets]]
id = "cmd"
sets = ["perf"]
runner = "command"
source = "script.sh"
command = ["sh", "{{output}}/script.sh"]
test_tag = "perf"
metric = "count"
cases = ["cmd.case"]
"#
    );
    assert!(matches!(
        BenchmarkRegistry::parse(&invalid_non_project_runner).unwrap_err(),
        RegistryError::InvalidTarget(TargetValidationError::ProjectTestFieldsRequireProjectTestRunner { target_id })
            if target_id == "cmd"
    ));
}
