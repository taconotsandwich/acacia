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
