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

#[test]
fn player_runtime_requests_reach_the_builders_effective_runtime() {
    use acacia_build::{BuildProfile, ManagedHostMode, TargetPlatform, resolve_managed_host_mode};
    for target in [
        TargetPlatform::MacOS,
        TargetPlatform::Linux,
        TargetPlatform::Windows,
        TargetPlatform::Android,
        TargetPlatform::IosSimulator,
    ] {
        for runtime in [
            TestRuntime::Default,
            TestRuntime::Coreclr,
            TestRuntime::Nativeaot,
        ] {
            if target.requires_nativeaot() && runtime == TestRuntime::Coreclr {
                continue;
            }
            let (profile, mode) = player_runtime(target, runtime).unwrap();
            if let Some(mode) = mode {
                acacia_build::validate_managed_mode_override(target, profile, mode).unwrap();
            }
            let effective = resolve_managed_host_mode(target, profile, mode, target).unwrap();
            let expected = if target.requires_nativeaot() || runtime == TestRuntime::Nativeaot {
                ManagedHostMode::NativeAot
            } else {
                ManagedHostMode::CoreClr
            };
            assert_eq!(effective, expected, "{target:?}/{runtime:?}");
            assert_eq!(
                profile == BuildProfile::Release,
                runtime != TestRuntime::Default
            );
            if target.requires_nativeaot() {
                assert!(
                    mode.is_none(),
                    "fixed mobile runtime must not receive a CLI override"
                );
            }
        }
    }
    assert_eq!(
        player_runtime(TargetPlatform::Web, TestRuntime::Default).unwrap(),
        (BuildProfile::Dev, None)
    );
}

#[test]
fn unsupported_player_runtimes_fail_before_resolving_a_project() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path().join("absent-project");
    for (target, runtime) in [
        (TestTarget::Android, TestRuntime::Coreclr),
        (TestTarget::IosSimulator, TestRuntime::Coreclr),
        (TestTarget::Web, TestRuntime::Coreclr),
        (TestTarget::Web, TestRuntime::Nativeaot),
    ] {
        let request = TestBuildRequest {
            host: TestHost::Player,
            target,
            runtime,
            ..Default::default()
        };
        let failure = project_image(
            &project,
            request,
            &Default::default(),
            &Arc::new(AtomicBool::new(false)),
        )
        .unwrap_err();
        assert_eq!(
            failure.kind,
            FailureKind::Capability,
            "{target:?}/{runtime:?}: {failure}"
        );
        assert!(!project.exists());
    }
}
