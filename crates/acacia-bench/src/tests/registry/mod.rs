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
