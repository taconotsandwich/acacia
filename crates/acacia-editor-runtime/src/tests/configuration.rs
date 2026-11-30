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
