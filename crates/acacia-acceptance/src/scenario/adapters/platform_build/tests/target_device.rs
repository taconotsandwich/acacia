use std::{cell::Cell, rc::Rc};

use super::*;

fn target_device_lease(
    target: PlatformTarget,
    probe_id: &str,
    runner: &str,
    device_id: &str,
) -> CapabilityProbeLease {
    CapabilityProbeLease::from_probe(
        ScenarioCapability::TargetDevice,
        probe_id,
        crate::CapabilityProbeFacts::TargetDevice {
            target,
            runner: runner.to_owned(),
            device_id: device_id.to_owned(),
        },
        (),
    )
    .expect("synthetic target-device lease must be internally valid")
}

fn containment_lease() -> CapabilityProbeLease {
    CapabilityProbeLease::complete_descendant_containment_for_test("containment", || {
        Some(crate::ProcessContainmentGuarantee::CompleteDescendantTree)
    })
}

fn decision_with_leases(leases: Vec<CapabilityProbeLease>) -> CapabilityExecutionDecision {
    let execution_id = crate::ScenarioExecutionId::ordinary(
        crate::GherkinScenarioId::parse("target-device-adapter-test-001").unwrap(),
    );
    let outcomes = leases
        .into_iter()
        .map(|probe| CapabilityPreflightOutcome::Available {
            requirement: runner_capability(probe.capability()),
            probe,
        })
        .collect();
    CapabilityExecutionDecision::for_test(execution_id, outcomes)
}

fn target_device_decision(
    target: PlatformTarget,
    runner: &str,
    device_id: &str,
) -> CapabilityExecutionDecision {
    decision_with_leases(vec![
        target_device_lease(target, "target-device-probe", runner, device_id),
        containment_lease(),
    ])
}

fn fixed_clock() -> ClockControl {
    ClockControl::Fixed(crate::FixedTimestep::parse("1/60").unwrap())
}

#[test]
fn windows_ios_and_android_install_with_exact_target_device_configuration() {
    for (target, runner, device_id) in [
        (
            PlatformTarget::Windows,
            "windows-device-runner",
            "windows-device-01",
        ),
        (PlatformTarget::Ios, "ios-device-runner", "ios-device-01"),
        (
            PlatformTarget::Android,
            "android-device-runner",
            "android-device-01",
        ),
    ] {
        let fixture = TestRoot::new(target.as_str());
        let decision = target_device_decision(target, runner, device_id);
        let mut resources = ScenarioAdapterResources::default();
        let adapter = PlatformBuildAdapter::install(
            target,
            fixed_clock(),
            &decision,
            fixture.path(),
            &mut resources,
        )
        .unwrap();

        assert_eq!(adapter.target(), target);
        assert_eq!(adapter.probe_id().unwrap(), "target-device-probe");
        let configuration = adapter.target_device_configuration().unwrap();
        assert_eq!(configuration.target(), target);
        assert_eq!(configuration.probe_id(), "target-device-probe");
        assert_eq!(configuration.runner(), runner);
        assert_eq!(configuration.device_id(), device_id);
        let expected_seconds =
            fixed_timestep_seconds(crate::FixedTimestep::parse("1/60").unwrap()).unwrap();
        assert_eq!(
            configuration.timestep_seconds_bits(),
            expected_seconds.to_bits()
        );
        assert_eq!(configuration.timestep_seconds(), expected_seconds);
        assert_eq!(
            adapter.installation().clock(),
            InstalledClockControl::FixedSeconds {
                seconds_bits: expected_seconds.to_bits(),
            }
        );

        let mut command = Command::new(runner);
        adapter.configure_child(&mut command).unwrap();
        let environment = command_environment(&command);
        assert_eq!(command.get_current_dir(), Some(fixture.path()));
        assert_eq!(
            environment
                .get(OsStr::new(TARGET_DEVICE_TARGET_ENV))
                .and_then(|value| value.as_deref()),
            Some(OsStr::new(target.as_str()))
        );
        assert_eq!(
            environment
                .get(OsStr::new(TARGET_DEVICE_PROBE_ENV))
                .and_then(|value| value.as_deref()),
            Some(OsStr::new("target-device-probe"))
        );
        assert_eq!(
            environment
                .get(OsStr::new(TARGET_DEVICE_ID_ENV))
                .and_then(|value| value.as_deref()),
            Some(OsStr::new(device_id))
        );
        assert_eq!(
            environment
                .get(OsStr::new(TARGET_DEVICE_TIMESTEP_BITS_ENV))
                .and_then(|value| value.as_deref()),
            Some(OsStr::new(
                format!("{:#010x}", expected_seconds.to_bits()).as_str()
            ))
        );
        assert!(!environment.contains_key(OsStr::new(PLATFORM_EXECUTABLE_IDENTITY_ENV)));

        assert!(resources.close_all().failures.is_empty());
        let error = adapter.target_device_configuration().unwrap_err();
        assert!(error.contains("closed"), "{error}");
    }
}

#[test]
fn target_device_install_rejects_facts_for_a_different_target() {
    let fixture = TestRoot::new("wrong-target");
    let decision = decision_with_leases(vec![
        target_device_lease(
            PlatformTarget::Android,
            "android-device-probe",
            "android-device-runner",
            "android-device-01",
        ),
        containment_lease(),
    ]);
    let error = PlatformBuildAdapter::install(
        PlatformTarget::Windows,
        fixed_clock(),
        &decision,
        fixture.path(),
        &mut ScenarioAdapterResources::default(),
    )
    .unwrap_err();
    assert!(
        error.contains("target `windows` retained target-device facts for `android`"),
        "{error}"
    );
}

#[test]
fn target_device_and_artifact_targets_reject_the_wrong_clock_class() {
    let target_fixture = TestRoot::new("target-clock");
    let target_decision = target_device_decision(
        PlatformTarget::Windows,
        "windows-device-runner",
        "windows-device-01",
    );
    for clock in [ClockControl::None, ClockControl::Wall] {
        let error = PlatformBuildAdapter::install(
            PlatformTarget::Windows,
            clock,
            &target_decision,
            target_fixture.path(),
            &mut ScenarioAdapterResources::default(),
        )
        .unwrap_err();
        assert!(error.contains("requires an exact fixed clock"), "{error}");
    }

    let artifact_fixture = TestRoot::new("artifact-clock");
    let (web_decision, _) = decision(PlatformTarget::WebWasm32, artifact_fixture.path());
    let error = PlatformBuildAdapter::install(
        PlatformTarget::WebWasm32,
        fixed_clock(),
        &web_decision,
        artifact_fixture.path(),
        &mut ScenarioAdapterResources::default(),
    )
    .unwrap_err();
    assert!(error.contains("requires `@clock:none`"), "{error}");
}

#[test]
fn target_device_install_rejects_duplicate_and_unexpected_leases() {
    let fixture = TestRoot::new("lease-inventory");
    let target = target_device_lease(
        PlatformTarget::Windows,
        "windows-device-probe",
        "windows-device-runner",
        "windows-device-01",
    );
    let containment = containment_lease();

    for (decision, expected) in [
        (
            decision_with_leases(vec![target.clone(), target.clone(), containment.clone()]),
            "duplicate `target-device` leases",
        ),
        (
            decision_with_leases(vec![
                target.clone(),
                containment.clone(),
                containment.clone(),
            ]),
            "duplicate `complete-descendant-containment` leases",
        ),
        (
            decision_with_leases(vec![
                target.clone(),
                containment.clone(),
                CapabilityProbeLease::from_probe(
                    ScenarioCapability::UnixEditorHost,
                    "unexpected-editor-host",
                    crate::CapabilityProbeFacts::UnixEditorHost {
                        operating_system: "test-os".to_owned(),
                        architecture: "test-arch".to_owned(),
                    },
                    (),
                )
                .unwrap(),
            ]),
            "unexpected `unix-editor-host` lease",
        ),
    ] {
        let error = PlatformBuildAdapter::install(
            PlatformTarget::Windows,
            fixed_clock(),
            &decision,
            fixture.path(),
            &mut ScenarioAdapterResources::default(),
        )
        .unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn target_device_child_requires_the_exact_retained_runner() {
    let fixture = TestRoot::new("exact-runner");
    let decision = target_device_decision(
        PlatformTarget::Windows,
        "retained-device-runner",
        "windows-device-01",
    );
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::Windows,
        fixed_clock(),
        &decision,
        fixture.path(),
        &mut resources,
    )
    .unwrap();
    let mut command = Command::new("different-runner");
    let error = adapter.configure_child(&mut command).unwrap_err();
    assert!(error.contains("does not match retained runner"), "{error}");
    assert_eq!(command.get_current_dir(), None);
}

#[test]
fn target_device_configuration_revalidates_the_retained_containment_lease() {
    let fixture = TestRoot::new("containment-drift");
    let complete = Rc::new(Cell::new(true));
    let observed = Rc::clone(&complete);
    let containment =
        CapabilityProbeLease::complete_descendant_containment_for_test("containment", move || {
            observed
                .get()
                .then_some(crate::ProcessContainmentGuarantee::CompleteDescendantTree)
        });
    let decision = decision_with_leases(vec![
        target_device_lease(
            PlatformTarget::Windows,
            "windows-device-probe",
            "windows-device-runner",
            "windows-device-01",
        ),
        containment,
    ]);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::Windows,
        fixed_clock(),
        &decision,
        fixture.path(),
        &mut resources,
    )
    .unwrap();
    complete.set(false);

    let error = adapter.target_device_configuration().unwrap_err();
    assert!(error.contains("guarantee drifted"), "{error}");
}
