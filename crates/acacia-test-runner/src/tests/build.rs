use super::*;

#[test]
fn canceled_build_requests_stop_before_project_resolution_for_every_host() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path().join("absent-project");
    for host in [TestHost::App, TestHost::Editor, TestHost::Player] {
        let request = TestBuildRequest {
            host,
            ..Default::default()
        };
        let failure = project_image(
            &project,
            request,
            &Default::default(),
            &Arc::new(AtomicBool::new(true)),
        )
        .unwrap_err();
        assert_eq!(failure.kind, FailureKind::Canceled, "{host:?}: {failure}");
        assert!(!project.exists());
    }
}

#[test]
fn incompatible_host_target_requests_fail_before_resolving_a_project() {
    let directory = tempfile::tempdir().unwrap();
    for request in [
        TestBuildRequest {
            target: TestTarget::Web,
            ..Default::default()
        },
        TestBuildRequest {
            host: TestHost::Editor,
            runtime: TestRuntime::Nativeaot,
            ..Default::default()
        },
    ] {
        let failure = project_image(
            &directory.path().join("absent-project"),
            request,
            &Default::default(),
            &Arc::new(AtomicBool::new(false)),
        )
        .unwrap_err();
        assert_eq!(failure.kind, FailureKind::Capability);
    }
}
