use std::ffi::OsStr;

use super::*;

mod probe;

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
fn teardown_drains_harnesses_without_devices() {
    static UNPROBED: GpuTestHarness = GpuTestHarness::new();
    REGISTERED_HARNESSES.lock().unwrap().push(&UNPROBED);
    drop_registered_harness_devices();
    assert!(REGISTERED_HARNESSES.lock().unwrap().is_empty());
    drop_registered_harness_devices();
    assert!(REGISTERED_HARNESSES.lock().unwrap().is_empty());
}
