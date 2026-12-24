use super::*;

const FAILURE_CLASSES: [GpuProbeFailureClass; 5] = [
    GpuProbeFailureClass::BackendUnavailable,
    GpuProbeFailureClass::AdapterEnumerationFailed,
    GpuProbeFailureClass::AdapterUnavailable,
    GpuProbeFailureClass::DeviceRequestFailed,
    GpuProbeFailureClass::InitializationFailed,
];

#[test]
fn requirement_parser_accepts_only_explicit_boolean_values() {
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
    assert!(parse_gpu_requirement(Some(OsStr::new(""))).is_err());
}

#[test]
fn adapter_parser_defaults_to_hardware_and_accepts_only_named_policies() {
    assert_eq!(parse_gpu_test_adapter(None).unwrap(), SoftwareAdapterPolicy::Forbid);
    assert_eq!(
        parse_gpu_test_adapter(Some(OsStr::new("hardware"))).unwrap(),
        SoftwareAdapterPolicy::Forbid
    );
    assert_eq!(
        parse_gpu_test_adapter(Some(OsStr::new("software"))).unwrap(),
        SoftwareAdapterPolicy::Require
    );
    assert_eq!(
        parse_gpu_test_adapter(Some(OsStr::new("any"))).unwrap(),
        SoftwareAdapterPolicy::Allow
    );
    assert!(parse_gpu_test_adapter(Some(OsStr::new("auto"))).is_err());
    assert!(parse_gpu_test_adapter(Some(OsStr::new(""))).is_err());
}

#[test]
fn an_adapters_facts_change_with_its_driver_and_not_with_the_memory_in_use() {
    let gpu = backend::Fixture::with_resources().gpu;
    let with = |used_bytes: u64, driver: &str| {
        let mut adapter = gpu.adapter_info().clone();
        adapter.driver = Some(driver.into());
        adapter.memory_heaps = vec![acacia_rhi::MemoryHeapInfo {
            index: 0,
            properties: acacia_rhi::MemoryPropertyFlags::DEVICE_LOCAL,
            budget_bytes: acacia_rhi::Fact::estimated(8192 - used_bytes),
            used_bytes: acacia_rhi::Fact::estimated(used_bytes),
        }];
        GpuFacts::new(gpu.backend(), &adapter).evidence_line()
    };
    assert_eq!(with(100, "driver 1"), with(200, "driver 1"));
    assert_ne!(with(100, "driver 1"), with(100, "driver 2"));
}

#[test]
fn successful_probe_runs_in_optional_and_required_modes() {
    let result: Result<(), GpuProbeFailure> = Ok(());
    assert_eq!(
        classify_probe(GpuRequirement::Optional, &result),
        GpuProbeDisposition::Run
    );
    assert_eq!(
        classify_probe(GpuRequirement::Required, &result),
        GpuProbeDisposition::Run
    );
}

#[test]
fn every_failure_class_skips_only_when_gpu_is_optional() {
    for class in FAILURE_CLASSES {
        let result: Result<(), GpuProbeFailure> = Err(GpuProbeFailure::new(class, "injected probe failure"));
        assert_eq!(
            classify_probe(GpuRequirement::Optional, &result),
            GpuProbeDisposition::Skip,
            "{class:?}"
        );
        assert_eq!(
            classify_probe(GpuRequirement::Required, &result),
            GpuProbeDisposition::Fail,
            "{class:?}"
        );
    }
}

#[test]
fn gpu_error_categories_preserve_failure_meaning() {
    let no_adapter = GpuError::NoAdapter(SelectionFailure::default());
    assert_eq!(
        GpuProbeFailure::from_gpu_error(&no_adapter).class,
        GpuProbeFailureClass::AdapterUnavailable
    );

    let enumeration = selection_error(SelectionOutcome::EnumerationFailed(
        "injected enumeration failure".to_string(),
    ));
    assert_eq!(
        GpuProbeFailure::from_gpu_error(&enumeration).class,
        GpuProbeFailureClass::AdapterEnumerationFailed
    );

    let device_request = selection_error(SelectionOutcome::OpenFailed("injected open failure".to_string()));
    assert_eq!(
        GpuProbeFailure::from_gpu_error(&device_request).class,
        GpuProbeFailureClass::DeviceRequestFailed
    );

    let invalid_backend = GpuError::InvalidBackend("bad backend".to_string());
    assert_eq!(
        GpuProbeFailure::from_gpu_error(&invalid_backend).class,
        GpuProbeFailureClass::BackendUnavailable
    );

    let initialization = GpuError::Command("bad initialization".to_string());
    assert_eq!(
        GpuProbeFailure::from_gpu_error(&initialization).class,
        GpuProbeFailureClass::InitializationFailed
    );
}

fn selection_error(outcome: SelectionOutcome) -> GpuError {
    GpuError::NoAdapter(SelectionFailure {
        diagnostics: crate::SelectionDiagnostics {
            attempts: vec![crate::SelectionAttempt {
                backend: crate::LinkedBackend {
                    id: acacia_rhi::BackendId::WGPU,
                    name: "wgpu".to_string(),
                },
                adapter: None,
                outcome,
            }],
        },
    })
}
