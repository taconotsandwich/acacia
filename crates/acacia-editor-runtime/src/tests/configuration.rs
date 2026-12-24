use super::*;

/// A Play host that does not link audio refuses a project that enables it,
/// where it would otherwise run the project without its audio.
#[test]
fn play_refuses_a_project_package_this_build_lacks() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-audio"], "");
    let mut app = RuntimePlayBackend::build_scripting_app();
    let error = RuntimePlayBackend::apply_project_engine_packages(&mut app, project.path(), &[])
        .expect_err("a project package missing from the build must not reach Play");
    let error = error.to_string();
    assert!(error.contains("`acacia-audio`"), "{error}");
    assert!(error.contains("not linked into this Play host"), "{error}");
}

/// A host that links a package links the packages it requires, so a project
/// that enables only the package is not refused for its requirement.
#[test]
fn play_accepts_a_project_package_whose_requirement_the_host_links_through_it() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-physics3d"], "");
    let mut app = RuntimePlayBackend::build_scripting_app();
    let outcome = RuntimePlayBackend::apply_project_engine_packages(&mut app, project.path(), &["acacia-physics3d"]);
    if let Err(error) = outcome {
        assert!(!error.to_string().contains("not linked into this Play host"), "{error}");
    }
}

#[test]
fn engine_packages_defaults_to_core_when_project_enables_none() {
    let project = no_package_project();
    let packages = crate::project_config::engine_packages(project.path(), RuntimeRole::Client).unwrap();
    assert_eq!(packages, vec!["acacia-core".to_string()]);
}
