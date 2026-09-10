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
