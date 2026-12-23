use crate::TestingSettings;
use crate::settings::{AuthoringSettingsProvider, SettingsProvider, SettingsScope, decode_authored_settings_table};

fn read(source: &str) -> Result<TestingSettings, crate::SettingsError> {
    TestingSettings::from_settings_table(&decode_authored_settings_table(source.as_bytes()).unwrap())
}

#[test]
fn testing_settings_default_to_the_project_caches_and_no_reports() {
    let settings = read("").unwrap();
    assert_eq!(settings, TestingSettings::default());
    assert_eq!(settings.artifact_root(), "caches/test-results");
    assert_eq!(settings.contracts(), None);
    assert_eq!(settings.coverage_report(), None);
    assert_eq!(settings.json_report(), None);
    assert_eq!(settings.junit_report(), None);
    assert_eq!(TestingSettings::KEY, "testing");
    assert_eq!(TestingSettings::SCOPE, SettingsScope::Project);
    assert_eq!(TestingSettings::TYPE_NAME, None);
}

#[test]
fn testing_settings_read_each_path_as_written() {
    let settings = read(
        r#"artifact_root = "out/runs"
contracts = "contracts.json"
coverage_report = "ci/coverage.json"
json_report = "ci/results.json"
junit_report = "ci/results.xml"
"#,
    )
    .unwrap();
    assert_eq!(settings.artifact_root(), "out/runs");
    assert_eq!(settings.contracts(), Some("contracts.json"));
    assert_eq!(settings.coverage_report(), Some("ci/coverage.json"));
    assert_eq!(settings.json_report(), Some("ci/results.json"));
    assert_eq!(settings.junit_report(), Some("ci/results.xml"));
}

#[test]
fn an_empty_report_path_names_no_report() {
    let settings =
        read("json_report = \"\"\njunit_report = \"  \"\ncontracts = \"\"\ncoverage_report = \"\"\n").unwrap();
    assert_eq!(settings, TestingSettings::default());
}

#[test]
fn a_testing_setting_that_is_not_a_string_is_refused() {
    for field in [
        "artifact_root",
        "contracts",
        "coverage_report",
        "json_report",
        "junit_report",
    ] {
        let error = read(&format!("{field} = 3\n")).unwrap_err();
        assert!(error.to_string().contains(field), "{error}");
    }
}

#[test]
fn a_testing_path_that_leaves_the_project_is_refused_when_read() {
    for field in [
        "artifact_root",
        "contracts",
        "coverage_report",
        "json_report",
        "junit_report",
    ] {
        for path in [
            "/tmp/results",
            "../results",
            "ci/../../results",
            "C:\\results",
            "\\\\server\\share\\results",
            "//server/share/results",
        ] {
            let error = read(&format!("{field} = {path:?}\n")).unwrap_err();
            assert!(
                matches!(
                    &error,
                    crate::SettingsError::InvalidValue { field: refused, message }
                        if refused == field && message.contains("is not a relative path inside the project")
                ),
                "{field} = {path}: {error}"
            );
        }
    }
}

#[test]
fn an_empty_results_folder_is_refused() {
    let error = read("artifact_root = \" \"\n").unwrap_err();
    assert!(
        matches!(&error, crate::SettingsError::InvalidValue { field, .. } if field == "artifact_root"),
        "{error}"
    );
}

#[test]
fn a_testing_path_keeps_the_form_it_was_written_in() {
    let settings = read("artifact_root = \"./out\\\\runs\"\n").unwrap();
    assert_eq!(settings.artifact_root(), "./out\\runs");
}

#[test]
fn testing_settings_write_back_what_they_read() {
    let settings = read("artifact_root = \"out\"\njson_report = \"results.json\"\n").unwrap();
    let table = settings.to_value_table().unwrap();
    assert_eq!(TestingSettings::from_value_table(&table).unwrap(), settings);
    let defaults = TestingSettings::default().to_value_table().unwrap();
    assert_eq!(
        TestingSettings::from_value_table(&defaults).unwrap(),
        TestingSettings::default()
    );
    let schema_keys: Vec<_> = TestingSettings::schema()
        .sections
        .iter()
        .flat_map(|section| section.fields.iter().map(|field| field.key.clone()))
        .collect();
    let mut table_keys: Vec<_> = defaults.keys().cloned().collect();
    let mut sorted_schema_keys = schema_keys.clone();
    sorted_schema_keys.sort();
    table_keys.sort();
    assert_eq!(sorted_schema_keys, table_keys);
}
