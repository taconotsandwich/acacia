use std::ffi::OsStr;

use super::*;

const FAILURE_CLASSES: [GpuProbeFailureClass; 5] = [
    GpuProbeFailureClass::BackendUnavailable,
    GpuProbeFailureClass::AdapterEnumerationFailed,
    GpuProbeFailureClass::AdapterUnavailable,
    GpuProbeFailureClass::DeviceRequestFailed,
    GpuProbeFailureClass::InitializationFailed,
];

#[test]
fn strict_requirement_parser_is_shared_from_the_owning_crate() {
    assert_eq!(parse_gpu_requirement(None).unwrap(), GpuRequirement::Optional);
    assert_eq!(
        parse_gpu_requirement(Some(OsStr::new("0"))).unwrap(),
        GpuRequirement::Optional
    );
    assert_eq!(
        parse_gpu_requirement(Some(OsStr::new("1"))).unwrap(),
        GpuRequirement::Required
    );
    assert!(parse_gpu_requirement(Some(OsStr::new("true"))).is_err());
}

#[test]
fn strict_adapter_parser_is_shared_from_the_owning_crate() {
    assert_eq!(
        parse_gpu_test_adapter(None).unwrap(),
        acacia_core::SoftwareAdapterPolicy::Forbid
    );
    assert_eq!(
        parse_gpu_test_adapter(Some(OsStr::new("hardware"))).unwrap(),
        acacia_core::SoftwareAdapterPolicy::Forbid
    );
    assert_eq!(
        parse_gpu_test_adapter(Some(OsStr::new("software"))).unwrap(),
        acacia_core::SoftwareAdapterPolicy::Require
    );
    assert_eq!(
        parse_gpu_test_adapter(Some(OsStr::new("any"))).unwrap(),
        acacia_core::SoftwareAdapterPolicy::Allow
    );
    assert!(parse_gpu_test_adapter(Some(OsStr::new("auto"))).is_err());
}

#[test]
fn every_failure_class_skips_only_when_gpu_is_optional() {
    for class in FAILURE_CLASSES {
        let optional = resolve_probe_with_requirement::<()>(
            GpuRequirement::Optional,
            Err(GpuProbeFailure::new(class, "injected probe failure")),
        );
        assert_eq!(optional, None, "{class:?}");

        let required = std::panic::catch_unwind(|| {
            resolve_probe_with_requirement::<()>(
                GpuRequirement::Required,
                Err(GpuProbeFailure::new(class, "injected probe failure")),
            )
        });
        assert!(required.is_err(), "{class:?}");
    }
}

#[test]
fn successful_probe_runs_in_optional_and_required_modes() {
    assert_eq!(
        resolve_probe_with_requirement(GpuRequirement::Optional, Ok(7_u8)),
        Some(7)
    );
    assert_eq!(
        resolve_probe_with_requirement(GpuRequirement::Required, Ok(9_u8)),
        Some(9)
    );
}

#[test]
fn evidence_lines_include_outcome_and_identity() {
    let failure = GpuProbeFailure::new(GpuProbeFailureClass::DeviceRequestFailed, "device denied");
    let line = failure.evidence_line();
    assert!(line.contains("outcome=unavailable"));
    assert!(line.contains("class=device-request-failed"));

    let facts = GpuFacts {
        backend_id: 7,
        backend_name: "test-backend".to_string(),
        adapter_backend_id: 8,
        adapter_index: 2,
        adapter_name: "test-adapter".to_string(),
        vendor_id: Some(10),
        device_id: Some(11),
        driver: Some("test-driver".to_string()),
        device_class: "virtual".to_string(),
    };
    let line = facts.evidence_line();
    assert!(line.contains("outcome=available"));
    assert!(line.contains("backend=\"test-backend\""));
    assert!(line.contains("adapter=\"test-adapter\""));
}

#[test]
fn successful_action_preserves_its_value() {
    let result: Result<_, GpuProbeFailure> = Ok(vec![3, 7, 11]);
    assert_eq!(gpu_action_or_skip(result), Some(vec![3, 7, 11]));
}

#[test]
fn failed_harness_probe_is_cached_and_exposes_evidence() {
    static HARNESS: GpuTestHarness = GpuTestHarness::new();
    assert!(HARNESS.evidence().is_none());
    for _ in 0..2 {
        let result = std::panic::catch_unwind(|| {
            HARNESS.get_or_probe(|| {
                assert!(HARNESS.evidence().is_none());
                Err(GpuError::InvalidBackend("injected harness failure".to_owned()))
            })
        });
        match gpu_requirement() {
            GpuRequirement::Optional => assert!(result.unwrap().is_none()),
            GpuRequirement::Required => assert!(result.is_err()),
        }
        let Some(GpuProbeEvidence::Unavailable(failure)) = HARNESS.evidence() else {
            panic!("a failed probe must retain its failure evidence");
        };
        assert!(failure.evidence_line().contains("injected harness failure"));
    }
}

#[test]
fn failed_harness_probe_reports_once() {
    let stderr = test_stderr("tests::failed_harness_probe_is_cached_and_exposes_evidence");
    let evidence: Vec<_> = stderr.lines().filter(|line| line.starts_with("gpu_probe ")).collect();
    assert_eq!(evidence.len(), 1, "{stderr}");
    assert!(evidence[0].contains("injected harness failure"), "{stderr}");
}

#[test]
fn failed_gpu_result_obeys_the_requirement() {
    let result =
        std::panic::catch_unwind(|| gpu_or_skip(Err(GpuError::InvalidBackend("injected result failure".to_owned()))));
    match gpu_requirement() {
        GpuRequirement::Optional => assert!(result.unwrap().is_none()),
        GpuRequirement::Required => assert!(result.is_err()),
    }
}

#[test]
fn failed_gpu_result_reports_its_cause() {
    let stderr = test_stderr("tests::failed_gpu_result_obeys_the_requirement");
    assert!(stderr.contains("injected result failure"), "{stderr}");
}

#[test]
fn linked_probe_retains_evidence_for_its_outcome() {
    let result = std::panic::catch_unwind(linked_gpu);
    match linked_gpu_evidence().expect("the linked probe must retain evidence") {
        GpuProbeEvidence::Available(facts) => {
            let device = result.unwrap().expect("an available probe returns its device");
            assert_eq!(facts.evidence_line(), GpuFacts::from_device(&device).evidence_line());
        }
        GpuProbeEvidence::Unavailable(failure) => {
            assert!(failure.evidence_line().contains("outcome=unavailable"));
            match gpu_requirement() {
                GpuRequirement::Optional => assert!(result.unwrap().is_none()),
                GpuRequirement::Required => assert!(result.is_err()),
            }
        }
    }
}

#[test]
#[should_panic]
fn project_helper_rejects_a_file_as_the_project_directory() {
    play_project_on_linked_gpu(&std::env::current_exe().unwrap());
}

#[test]
fn teardown_drains_harnesses_without_devices() {
    static UNPROBED: GpuTestHarness = GpuTestHarness::new();
    REGISTERED_HARNESSES.lock().unwrap().push(&UNPROBED);
    drop_registered_harness_devices();
    assert!(REGISTERED_HARNESSES.lock().unwrap().is_empty());
    drop_registered_harness_devices();
    assert!(REGISTERED_HARNESSES.lock().unwrap().is_empty());
}

fn test_stderr(name: &str) -> String {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .output()
        .unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{stderr}");
    assert!(String::from_utf8(output.stdout).unwrap().contains("1 passed"));
    stderr
}
