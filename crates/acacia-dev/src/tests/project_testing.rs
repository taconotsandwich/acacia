#[test]
fn project_testing_fast_steps_select_unit_evidence_without_authored_builds() {
    let steps = fast_steps();
    let native = steps
        .iter()
        .find(|step| step.id.as_str() == "fast.test-framework-native-sdk")
        .unwrap();
    let EvidencePolicy::LibtestTarget(target) = &native.evidence_policy else {
        panic!("native SDK checks require parsed test evidence");
    };
    assert_eq!(target.required_suites.len(), 1);
    assert!(!target.selection.ignored_only);
    assert!(!target.selection.include_ignored);
    assert!(native.args.contains(&"native"));
    for id in [
        "fast.test-framework-native-sdk",
        "fast.test-framework-derive",
        "fast.test-framework-host",
        "fast.test-framework-process",
        "fast.test-framework-runner",
        "fast.test-framework-cli",
    ] {
        let step = steps.iter().find(|step| step.id.as_str() == id).unwrap();
        assert!(step.args.contains(&"--lib"));
        assert!(!step.args.contains(&"--test"));
        assert!(!step.args.contains(&"--ignored"));
        assert_eq!(step.configuration_error(), None, "{id}");
        let EvidencePolicy::LibtestTarget(target) = &step.evidence_policy else {
            panic!("each package needs parsed test evidence");
        };
        assert_eq!(target.packages.len(), 1, "{id}");
    }
    let runner = steps
        .iter()
        .find(|step| step.id.as_str() == "fast.test-framework-runner")
        .unwrap();
    assert!(runner.args.contains(&"--no-default-features"));
    let managed = steps
        .iter()
        .find(|step| step.id.as_str() == "fast.dotnet-testing-tests")
        .unwrap();
    assert!(matches!(
        managed.evidence_policy,
        EvidencePolicy::DotnetTestTarget(_)
    ));
    assert!(managed.args.contains(&"-p:AcaciaEditor=true"));
    assert_eq!(managed.configuration_error(), None);
}

#[test]
fn project_testing_cli_process_checks_require_the_real_binary_suite() {
    let step = fast_steps()
        .into_iter()
        .find(|step| step.id.as_str() == "fast.test-framework-cli-process")
        .unwrap();
    let EvidencePolicy::LibtestTarget(target) = &step.evidence_policy else {
        panic!("CLI process execution must produce parsed test evidence");
    };
    assert_eq!(
        target.required_suites,
        vec![LibtestSuite::new(
            "acacia-cli",
            CargoTestTarget::IntegrationTest("project_test_process"),
        )
        .unix_only()]
    );
    assert_eq!(target.selection, LibtestSelection::new(None, false, false));
    assert_eq!(step.kind, StepKind::HostRequired(HostPlatform::UnixDesktop));
    assert!(step
        .args
        .windows(2)
        .any(|pair| pair == ["--features", "test"]));
    assert!(step.configuration_error().is_none());
}

#[test]
fn project_testing_managed_evidence_rejects_unmodeled_build_properties() {
    let step = fast_steps()
        .into_iter()
        .find(|step| step.id.as_str() == "fast.dotnet-testing-tests")
        .unwrap();
    for (project, artifacts, properties) in [
        (
            "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj",
            Some("target/acacia-dev/managed-testing"),
            vec!["-p:AcaciaEditor=true"],
        ),
        (
            "dotnet/Acacia/Testing/Tests/Acacia.Testing.Tests.csproj",
            Some("target/acacia-dev/other-testing"),
            vec!["-p:AcaciaEditor=true"],
        ),
        (
            "dotnet/Acacia/Testing/Tests/Acacia.Testing.Tests.csproj",
            Some("target/acacia-dev/managed-testing"),
            vec!["-p:AcaciaEditor=true", "-p:VSTestNoBuild=true"],
        ),
    ] {
        let mut changed = step.clone();
        let EvidencePolicy::DotnetTestTarget(target) = &mut changed.evidence_policy else {
            unreachable!()
        };
        target.command.project = project;
        target.command.artifacts_path = artifacts;
        target.command.properties = properties;
        changed.args = target.command.args();
        assert!(changed.configuration_error().is_some(), "{project}");
    }
}

#[test]
fn project_testing_authored_steps_serialize_builds_and_require_executed_cases() {
    let tier = VerifyTier::parse("test-framework").unwrap();
    let steps = tier.steps();
    let authored = steps
        .iter()
        .filter(|step| {
            step.args.contains(&"acacia-test-runner") && step.args.contains(&"--ignored")
        })
        .collect::<Vec<_>>();
    assert_eq!(authored.len(), 8);
    for step in &authored {
        assert!(step
            .args
            .windows(2)
            .any(|pair| pair == ["--features", "build"]));
        assert!(step.args.contains(&"--test-threads=1"));
        assert!(step
            .scheduling_resources()
            .contains(&StepResource::ProjectPlayBuild));
        assert!(step.no_cache);
        assert_eq!(step.kind, StepKind::HostRequired(HostPlatform::UnixDesktop));
        assert!(step.timeout >= Duration::from_secs(3_600));
        let EvidencePolicy::LibtestTarget(target) = &step.evidence_policy else {
            panic!("authored case execution must produce parsed test evidence");
        };
        assert!(target.selection.ignored_only);
        assert_eq!(target.required_suites.len(), 1);
        assert!(matches!(
            target.required_suites[0].target,
            CargoTestTarget::IntegrationTest(_)
        ));
        assert!(step.configuration_error().is_none(), "{}", step.id.as_str());
    }
    for id in [
        "player.project-tests-coreclr",
        "player.project-tests-nativeaot",
    ] {
        let step = authored.iter().find(|step| step.id.as_str() == id).unwrap();
        let EvidencePolicy::LibtestTarget(target) = &step.evidence_policy else {
            unreachable!()
        };
        assert!(target.selection.exact);
        assert!(target.selection.filter.is_some());
        assert!(step
            .scheduling_resources()
            .contains(&StepResource::DotnetOutput));
    }
    let desktop = authored
        .iter()
        .find(|step| step.id.as_str() == "player.project-tests-native")
        .unwrap();
    let EvidencePolicy::LibtestTarget(target) = &desktop.evidence_policy else {
        unreachable!()
    };
    assert!(target.selection.exact);
    assert_eq!(
        target.selection.filter,
        Some("native_cases_execute_in_the_packaged_player_with_packed_assets")
    );
    let fast = fast_steps();
    assert!(authored
        .iter()
        .all(|step| !fast.iter().any(|member| member.id == step.id)));
}

#[test]
fn project_testing_registered_tier_is_in_complete_validation() {
    let all = all_steps();
    for member in VerifyTier::TestFramework.steps() {
        assert!(
            all.iter().any(|step| step.id == member.id),
            "missing {}",
            member.id.as_str()
        );
    }
    assert!(!VerifyTier::TestFramework.is_aggregate());
}

#[test]
fn project_testing_headless_and_gpu_checks_use_separate_positive_selections() {
    let fast = fast_steps();
    for (id, filter) in [
        (
            "fast.test-framework-sessions",
            "full::testing::tests::session_tests",
        ),
        ("fast.test-framework-ui", "full::testing::tests::ui_tests"),
    ] {
        let step = fast.iter().find(|step| step.id.as_str() == id).unwrap();
        assert!(step.args.contains(&filter));
        assert!(!step.args.contains(&"--skip"));
        assert_eq!(step.evidence_policy.required_capability(), None);
        assert!(step.configuration_error().is_none());
    }
    let steps = VerifyTier::TestFramework.steps();
    for (id, filter, fixture_worker) in [
        (
            "gpu.project-tests-capture",
            "full::testing::tests::rendering_tests",
            false,
        ),
        (
            "gpu.project-tests-editor-capture",
            "full::testing::editor_rendering_tests",
            true,
        ),
        (
            "gpu.project-tests-viewport-capture",
            "viewport::tests::capture",
            false,
        ),
    ] {
        let gpu = steps.iter().find(|step| step.id.as_str() == id).unwrap();
        assert!(gpu.args.contains(&filter));
        assert!(!gpu.args.contains(&"--test-threads=1"));
        assert_eq!(
            gpu.evidence_policy.required_capability(),
            Some(RequiredCapabilityKind::GpuAdapter)
        );
        assert!(gpu.scheduling_resources().contains(&StepResource::Gpu));
        assert!(gpu_steps().iter().any(|step| step.id == gpu.id));
        assert_eq!(
            gpu.workspace_env
                .iter()
                .any(|(key, _)| *key == "ACACIA_IMPORT_FIXTURE_WORKER_PATH"),
            fixture_worker
        );
        assert!(gpu.configuration_error().is_none(), "{id}");
    }
}

#[test]
fn project_testing_browser_capture_requires_authored_pixels_without_native_probe_claims() {
    let steps = VerifyTier::TestFramework.steps();
    let browser = steps
        .iter()
        .find(|step| step.id.as_str() == "web.project-tests-managed-capture")
        .unwrap();
    let EvidencePolicy::LibtestTarget(target) = &browser.evidence_policy else {
        panic!("the browser harness supplies authored PNG proof through libtest");
    };
    assert_eq!(
        target.selection,
        LibtestSelection::new(
            Some("managed_camera_frames_are_captured_in_the_browser_player"),
            true,
            true,
        )
    );
    for resource in [
        StepResource::Gpu,
        StepResource::DotnetOutput,
        StepResource::ProjectPlayBuild,
    ] {
        assert!(browser.scheduling_resources().contains(&resource));
    }
    assert_eq!(browser.evidence_policy.required_capability(), None);
    assert!(!gpu_steps().iter().any(|step| step.id == browser.id));
    assert!(browser.no_cache);
    assert!(browser.configuration_error().is_none());
}
