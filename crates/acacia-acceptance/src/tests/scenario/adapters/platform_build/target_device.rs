use std::{cell::Cell, path::Path, path::PathBuf, rc::Rc};

use super::*;
use crate::executable_artifact::ExecutableFileIdentity;

fn target_device_lease(
    target: PlatformTarget,
    probe_id: &str,
    runner: &Path,
    device_id: &str,
) -> CapabilityProbeLease {
    let adb = (target == PlatformTarget::Android).then(|| {
        let adb = test_adb(runner);
        executable(&adb);
        ExecutableFileIdentity::capture(adb.canonicalize().unwrap()).unwrap()
    });
    let owner = TargetDeviceOwner::capture(target, runner.to_path_buf(), device_id.to_owned(), adb)
        .expect("target-device owner must capture the exact test runner");
    let facts = owner.facts();
    CapabilityProbeLease::from_target_device_probe(probe_id, facts, owner)
        .expect("target-device lease must be internally valid")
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
    runner: &Path,
    device_id: &str,
) -> CapabilityExecutionDecision {
    decision_with_leases(vec![
        target_device_lease(target, "target-device-probe", runner, device_id),
        containment_lease(),
    ])
}

fn target_runner(fixture: &TestRoot) -> PathBuf {
    let path = fixture
        .root
        .join(crate::executable_artifact::ExecutableRole::TargetDeviceRunner.file_name());
    executable(&path);
    path.canonicalize().unwrap()
}

fn test_adb(runner: &Path) -> PathBuf {
    runner.parent().unwrap().join("platform-tools/adb")
}

fn fixed_clock() -> ClockControl {
    ClockControl::Fixed(crate::FixedTimestep::parse("1/60").unwrap())
}

#[test]
fn windows_ios_and_android_install_with_exact_target_device_configuration() {
    for (target, device_id) in [
        (PlatformTarget::Windows, "windows-device-01"),
        (PlatformTarget::Ios, "ios-device-01"),
        (PlatformTarget::Android, "android-device-01"),
    ] {
        let fixture = TestRoot::new(target.as_str());
        let runner = target_runner(&fixture);
        let decision = target_device_decision(target, &runner, device_id);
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
        assert_eq!(
            configuration.runner_byte_length(),
            b"reviewed platform tool executable".len() as u64
        );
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

        let mut command = Command::new(&runner);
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
        let path = environment
            .get(OsStr::new("PATH"))
            .and_then(Option::as_ref)
            .map(|path| std::env::split_paths(path).collect::<Vec<_>>());
        let expected_path = match target {
            PlatformTarget::Android => Some(
                [
                    vec![test_adb(&runner).parent().unwrap().to_path_buf()],
                    expected_system_command_directories(),
                ]
                .concat(),
            ),
            PlatformTarget::Ios => Some(expected_system_command_directories()),
            _ => None,
        };
        assert_eq!(path, expected_path);

        assert!(resources.close_all().failures.is_empty());
        let error = adapter.target_device_configuration().unwrap_err();
        assert!(error.contains("closed"), "{error}");
    }
}

#[test]
fn target_device_install_rejects_facts_for_a_different_target() {
    let fixture = TestRoot::new("wrong-target");
    let runner = target_runner(&fixture);
    let decision = decision_with_leases(vec![
        target_device_lease(
            PlatformTarget::Android,
            "android-device-probe",
            &runner,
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
    let runner = target_runner(&target_fixture);
    let target_decision =
        target_device_decision(PlatformTarget::Windows, &runner, "windows-device-01");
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
    let runner = target_runner(&fixture);
    let target = target_device_lease(
        PlatformTarget::Windows,
        "windows-device-probe",
        &runner,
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
    let runner = target_runner(&fixture);
    let decision = target_device_decision(PlatformTarget::Windows, &runner, "windows-device-01");
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::Windows,
        fixed_clock(),
        &decision,
        fixture.path(),
        &mut resources,
    )
    .unwrap();
    let mut command = Command::new(fixture.root.join("different-runner"));
    let error = adapter.configure_child(&mut command).unwrap_err();
    assert!(error.contains("does not match retained runner"), "{error}");
    assert_eq!(command.get_current_dir(), None);
}

#[test]
fn target_device_configuration_revalidates_the_retained_containment_lease() {
    let fixture = TestRoot::new("containment-drift");
    let runner = target_runner(&fixture);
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
            &runner,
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

#[test]
fn target_device_close_revalidates_the_exact_runner() {
    let fixture = TestRoot::new("runner-drift");
    let runner = target_runner(&fixture);
    let decision = target_device_decision(PlatformTarget::Windows, &runner, "windows-device-01");
    let mut resources = ScenarioAdapterResources::default();
    let _adapter = PlatformBuildAdapter::install(
        PlatformTarget::Windows,
        fixed_clock(),
        &decision,
        fixture.path(),
        &mut resources,
    )
    .unwrap();

    fs::write(&runner, b"changed target runner").unwrap();
    let report = resources.close_all();

    assert_eq!(report.failures.len(), 1);
    assert!(
        report.failures[0].message.contains("target-device runner"),
        "{report:#?}"
    );
    assert!(
        report.failures[0].message.contains("changed"),
        "{report:#?}"
    );
}

#[test]
fn android_target_device_close_revalidates_the_retained_adb() {
    let fixture = TestRoot::new("adb-drift");
    let runner = target_runner(&fixture);
    let decision = target_device_decision(PlatformTarget::Android, &runner, "emulator-5554");
    let mut resources = ScenarioAdapterResources::default();
    let _adapter = PlatformBuildAdapter::install(
        PlatformTarget::Android,
        fixed_clock(),
        &decision,
        fixture.path(),
        &mut resources,
    )
    .unwrap();

    fs::write(test_adb(&runner), b"changed adb").unwrap();
    let report = resources.close_all();

    assert_eq!(report.failures.len(), 1);
    assert!(
        report.failures[0].message.contains("Android SDK adb"),
        "{report:#?}"
    );
}
