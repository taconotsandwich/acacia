use super::*;

fn write_settings(project: &Path, contents: &str) {
    let directory = project.join("settings/project");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("testing.acaciadata"), contents).unwrap();
}

fn project() -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path().canonicalize().unwrap();
    (directory, project)
}

#[test]
fn a_project_without_testing_settings_keeps_results_in_its_caches() {
    let (_directory, project) = project();
    assert_eq!(
        TestOutputs::read(&project).unwrap(),
        TestOutputs {
            artifact_root: project.join("caches/test-results"),
            contracts: None,
            coverage_report: None,
            json_report: None,
            junit_report: None,
        }
    );
}

#[test]
fn every_path_the_settings_name_resolves_in_the_project() {
    let (_directory, project) = project();
    std::fs::write(project.join("contracts.json"), "{}").unwrap();
    write_settings(
        &project,
        r#"artifact_root = "out/runs"
contracts = "contracts.json"
coverage_report = "ci/coverage.json"
json_report = "ci/results.json"
junit_report = "ci\\results.xml"
"#,
    );
    assert_eq!(
        TestOutputs::read(&project).unwrap(),
        TestOutputs {
            artifact_root: project.join("out/runs"),
            contracts: Some(project.join("contracts.json")),
            coverage_report: Some(project.join("ci/coverage.json")),
            json_report: Some(project.join("ci/results.json")),
            junit_report: Some(project.join("ci/results.xml")),
        }
    );
    assert!(!project.join("ci").exists());
    assert!(!project.join("out").exists());
}

#[test]
fn paths_that_leave_the_project_are_refused_and_nothing_is_written() {
    let (_directory, project) = project();
    let outside = project.parent().unwrap().join("outside.json");
    for (field, path) in [
        ("artifact_root", "/tmp/results"),
        ("artifact_root", "../results"),
        ("json_report", outside.to_str().unwrap()),
        ("json_report", "../outside.json"),
        ("junit_report", "ci/../../outside.xml"),
        ("coverage_report", "C:\\outside.json"),
        ("contracts", "../contracts.json"),
    ] {
        write_settings(&project, &format!("{field} = {path:?}\n"));
        let failure = TestOutputs::read(&project).unwrap_err();
        assert_eq!(failure.kind, FailureKind::Setup, "{field} = {path}");
        assert!(
            failure.message.contains("testing.acaciadata")
                && failure.message.contains(&format!("invalid value for '{field}'"))
                && failure.message.contains("is not a relative path inside the project"),
            "{field} = {path}: {}",
            failure.message
        );
    }
    let entries: Vec<_> = std::fs::read_dir(&project)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(entries, ["settings"]);
    assert!(!outside.exists());
}

#[test]
fn a_coverage_report_needs_a_contract_catalog() {
    let (_directory, project) = project();
    write_settings(&project, "coverage_report = \"ci/coverage.json\"\n");
    let failure = TestOutputs::read(&project).unwrap_err();
    assert_eq!(failure.kind, FailureKind::Setup);
    assert!(failure.message.contains("'contracts'"), "{}", failure.message);
}

#[test]
fn a_missing_contract_catalog_is_refused() {
    let (_directory, project) = project();
    write_settings(&project, "contracts = \"contracts.json\"\n");
    let failure = TestOutputs::read(&project).unwrap_err();
    assert_eq!(failure.kind, FailureKind::Setup);
    assert!(
        failure.message.contains("testing setting 'contracts'"),
        "{}",
        failure.message
    );
}

#[test]
fn a_settings_value_that_is_not_a_path_is_refused() {
    let (_directory, project) = project();
    write_settings(&project, "json_report = 7\n");
    let failure = TestOutputs::read(&project).unwrap_err();
    assert_eq!(failure.kind, FailureKind::Setup);
    assert!(failure.message.contains("json_report"), "{}", failure.message);
}

#[cfg(unix)]
#[test]
fn a_report_behind_a_link_out_of_the_project_is_refused() {
    let (_directory, project) = project();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), project.join("ci")).unwrap();
    write_settings(&project, "json_report = \"ci/results.json\"\n");
    let failure = TestOutputs::read(&project).unwrap_err();
    assert_eq!(failure.kind, FailureKind::Setup);
    assert!(
        failure.message.contains("resolves outside the project"),
        "{}",
        failure.message
    );
    assert!(std::fs::read_dir(outside.path()).unwrap().next().is_none());
}
