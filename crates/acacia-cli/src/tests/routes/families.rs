//! The package, engine package and test routes.

use super::*;

const PACKAGES: &str = r#"
[[package]]
name = "leaf"
version = "1.0.0"
source = "src"
commit = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
dependencies = []

[[package]]
name = "base"
version = "2.0.0"
source = "src"
commit = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
dependencies = ["leaf"]
"#;

fn locked_project() -> tempfile::TempDir {
    let project = project();
    let lock = format!("version = {}\n{PACKAGES}", acacia_pkg::lockfile::LOCKFILE_VERSION);
    std::fs::write(project.path().join("packages.lock"), lock).unwrap();
    project
}

#[test]
fn packages_list_answers_the_lock_and_says_when_there_is_none() {
    let project = project();
    let reply = call(api::PROJECT_PACKAGES_LIST, Some(project.path()), json!({})).unwrap();
    assert_eq!(reply.value.unwrap(), json!({"locked":false,"packages":[]}));

    let project = locked_project();
    let reply = call(api::PROJECT_PACKAGES_LIST, Some(project.path()), json!({})).unwrap();
    let value = reply.value.clone().unwrap();
    assert_eq!(value["locked"], true);
    assert_eq!(
        value["packages"][0],
        json!({
            "name":"leaf",
            "version":"1.0.0",
            "source":"src",
            "commit":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "localOverride":false
        })
    );
    assert_eq!(value["packages"].as_array().unwrap().len(), 2);
    let job = recorded(project.path(), &reply);
    assert_eq!(job.status, JobStatus::Succeeded);
    assert_eq!(job.label, api::PROJECT_PACKAGES_LIST);
    assert_eq!(job.result.unwrap()["value"], read_back(&value));
}

#[test]
fn packages_remove_refuses_a_package_another_needs_and_removes_the_rest() {
    let project = locked_project();
    let root = project.path();
    let reply = call(api::PROJECT_PACKAGES_REMOVE, Some(root), json!({"name":"leaf"})).unwrap();
    assert!(reply.value.is_none());
    assert!(reply.error.is_some());
    assert_eq!(recorded(root, &reply).status, JobStatus::Failed);
    assert!(
        std::fs::read_to_string(root.join("packages.lock"))
            .unwrap()
            .contains("leaf")
    );

    let reply = call(api::PROJECT_PACKAGES_REMOVE, Some(root), json!({"name":"base"})).unwrap();
    assert_eq!(reply.value.clone().unwrap(), json!({"removed":"base"}));
    assert!(reply.error.is_none());
    assert_eq!(recorded(root, &reply).status, JobStatus::Succeeded);
    assert!(
        !std::fs::read_to_string(root.join("packages.lock"))
            .unwrap()
            .contains("base")
    );
}

#[test]
fn packages_install_with_nothing_declared_installs_nothing() {
    let project = project();
    let reply = call(api::PROJECT_PACKAGES_INSTALL, Some(project.path()), json!({})).unwrap();
    assert_eq!(reply.value.unwrap(), json!({"packages":[]}));
    assert!(reply.error.is_none());
}

#[test]
fn packages_override_path_names_the_file_and_creates_it_on_request() {
    let project = project();
    let root = project.path();
    let named = call(api::PROJECT_PACKAGES_OVERRIDE_PATH, Some(root), json!({}))
        .unwrap()
        .value
        .unwrap();
    let path = std::path::PathBuf::from(named["path"].as_str().unwrap());
    assert!(!path.exists());
    let created = call(api::PROJECT_PACKAGES_OVERRIDE_PATH, Some(root), json!({"create":true}))
        .unwrap()
        .value
        .unwrap();
    assert_eq!(created, named);
    assert!(path.is_file());
}

#[test]
fn packages_new_scaffolds_a_package_outside_any_project() {
    let folder = tempfile::tempdir().unwrap();
    let package = folder.path().join("fancy-package");
    let reply = call(api::PROJECT_PACKAGES_NEW, None, json!({"name":package})).unwrap();
    assert!(reply.job_id.is_none());
    assert!(reply.error.is_none());
    assert_eq!(reply.value.unwrap(), Value::Null);
    assert!(package.join("package.toml").is_file());

    let reply = call(api::PROJECT_PACKAGES_NEW, None, json!({"name":package})).unwrap();
    assert!(matches!(reply.error, Some(CliError::DirectoryAlreadyExists { .. })));
}

#[test]
fn packages_publish_refuses_a_version_that_is_not_semver_before_touching_git() {
    let folder = tempfile::tempdir().unwrap();
    let package = folder.path().join("fancy-package");
    call(api::PROJECT_PACKAGES_NEW, None, json!({"name":package})).unwrap();
    let before = std::fs::read_to_string(package.join("package.toml")).unwrap();
    let reply = call(
        api::PROJECT_PACKAGES_PUBLISH,
        None,
        json!({"package":package,"version":"next"}),
    )
    .unwrap();
    assert!(matches!(reply.error, Some(CliError::InvalidVersion { .. })));
    assert_eq!(std::fs::read_to_string(package.join("package.toml")).unwrap(), before);
}

#[test]
fn engine_packages_are_read_and_replaced_in_the_manifest() {
    let project = project();
    let root = project.path();
    let listed = call(api::PROJECT_ENGINE_PACKAGES_LIST, Some(root), json!({}))
        .unwrap()
        .value
        .unwrap();
    assert_eq!(listed["requested"], json!([]));
    let catalog = listed["packages"].as_array().unwrap();
    let import = catalog
        .iter()
        .find(|package| package["id"] == "acacia-import-obj")
        .unwrap();
    assert_eq!(import["requested"], false);
    assert_eq!(import["enabled"], false);

    let reply = call(
        api::PROJECT_ENGINE_PACKAGES_SET_ENABLED,
        Some(root),
        json!({"enabled":["acacia-import-obj"]}),
    )
    .unwrap();
    assert!(reply.error.is_none(), "{:?}", reply.error);
    let set = reply.value.clone().unwrap();
    assert_eq!(set["requested"], json!(["acacia-import-obj"]));
    assert!(
        set["enabled"]
            .as_array()
            .unwrap()
            .iter()
            .any(|id| id == "acacia-import-obj")
    );
    assert_eq!(recorded(root, &reply).result.unwrap()["value"], read_back(&set));
    assert!(
        std::fs::read_to_string(root.join("acacia.toml"))
            .unwrap()
            .contains("enabled = [\"acacia-import-obj\"]")
    );

    let listed = call(api::PROJECT_ENGINE_PACKAGES_LIST, Some(root), json!({}))
        .unwrap()
        .value
        .unwrap();
    assert_eq!(listed["requested"], json!(["acacia-import-obj"]));
}

#[test]
fn engine_packages_the_catalog_refuses_leave_the_manifest_as_it_was() {
    let project = project();
    let root = project.path();
    let before = std::fs::read_to_string(root.join("acacia.toml")).unwrap();
    let reply = call(
        api::PROJECT_ENGINE_PACKAGES_SET_ENABLED,
        Some(root),
        json!({"enabled":["no-such-package"]}),
    )
    .unwrap();
    assert!(reply.error.is_some());
    assert!(reply.value.is_none());
    assert_eq!(recorded(root, &reply).status, JobStatus::Failed);
    assert_eq!(std::fs::read_to_string(root.join("acacia.toml")).unwrap(), before);
}

#[cfg(feature = "test")]
#[test]
fn a_test_call_the_spec_refuses_leaves_no_job() {
    let project = project();
    for (api, arguments) in [
        (api::PROJECT_TEST_RUN, json!({"suite":"doctest"})),
        (api::PROJECT_TEST_RUN, json!({"target":"ios-device"})),
        (api::PROJECT_TEST_RUN, json!({"format":"xml"})),
        (api::PROJECT_TEST_LIST, json!({"host":"app"})),
        (api::PROJECT_TEST_LIST, json!({"tags":"smoke"})),
        (api::PROJECT_TEST_RUN, json!({"artifactRoot":"/tmp/results"})),
        (api::PROJECT_TEST_RUN, json!({"contracts":"/tmp/contracts.json"})),
        (api::PROJECT_TEST_RUN, json!({"coverageReport":"/tmp/coverage.json"})),
        (api::PROJECT_TEST_RUN, json!({"jsonReport":"/tmp/results.json"})),
        (api::PROJECT_TEST_RUN, json!({"junitReport":"/tmp/results.xml"})),
    ] {
        assert!(
            call(api, Some(project.path()), arguments.clone()).is_err(),
            "{arguments}"
        );
    }
    assert!(!project.path().join(".acacia").exists());
}
