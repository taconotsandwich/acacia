use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
};

use acacia_gpu::{GpuError, SelectionFailure};
use acacia_rhi::DeviceClass;
use acacia_script_cs::hosting::hostfxr::HostfxrError;

use super::*;
use crate::contract::{
    AcceptanceEnvironment, AutomationMode,
    execution::{
        CapabilityPreflightOutcome, GPU_CAPABILITY_ENV, RunnerCapability, UNIX_EDITOR_HOST_CAPABILITY_ENV,
        preflight_runner_capability_values,
    },
};

fn gpu_facts() -> CapabilityProbeFacts {
    CapabilityProbeFacts::Gpu {
        backend_id: 0x4d45_5441_4c00_0000,
        backend_name: "metal".to_owned(),
        adapter_backend_index: 2,
        adapter_name: "Observed adapter".to_owned(),
        device_class: DeviceClass::Integrated,
        vendor_id: Some(0x106b),
        device_id: Some(7),
        driver: Some("observed-driver".to_owned()),
        selection_attempt_count: 3,
    }
}

fn hostfxr_path(version: &str) -> PathBuf {
    std::env::temp_dir()
        .join("dotnet")
        .join("host")
        .join("fxr")
        .join(version)
        .join(hostfxr_library_name())
}

extern "C" fn matching_marker() -> u32 {
    acacia_script_cs::host_marker::ACACIA_FFI_ABI_VERSION
}

extern "C" fn wrong_marker() -> u32 {
    0
}

fn assert_failed<Owner>(result: ConcreteProbeResult<Owner>, expected: &str) {
    let ConcreteProbeResult::Failed { reason } = result else {
        panic!("probe result must be failed");
    };
    assert!(reason.contains(expected), "expected `{expected}` in `{reason}`");
}

#[test]
fn gpu_facts_retain_exact_observation_and_owner() {
    let owner = Rc::new(Cell::new(17_u32));
    let retained_owner = Rc::downgrade(&owner);
    let mut registry = CapabilityProbeRegistry::default();
    registry
        .register_available(
            CapabilityProbeLease::from_probe(ScenarioCapability::Gpu, GPU_PROBE_ID, gpu_facts(), Rc::clone(&owner))
                .unwrap(),
        )
        .unwrap();
    drop(owner);

    let requirement = RunnerCapability {
        capability: ScenarioCapability::Gpu,
        environment_variable: GPU_CAPABILITY_ENV,
        required_value: "1",
    };
    let summary = preflight_runner_capability_values(&[requirement], &registry, |_| Some("1".into()));
    let CapabilityPreflightOutcome::Available { probe, .. } = &summary.outcomes()[0] else {
        panic!("GPU probe must be available");
    };
    assert_eq!(probe.facts(), &gpu_facts());
    let retained = retained_owner
        .upgrade()
        .expect("available GPU lease must retain its synthetic owner");
    assert_eq!(retained.get(), 17);
    retained.set(23);
    assert_eq!(retained.get(), 23);
}

#[test]
fn invalid_gpu_observations_are_not_available() {
    let mut zero_backend = gpu_facts();
    let CapabilityProbeFacts::Gpu { backend_id, .. } = &mut zero_backend else {
        unreachable!();
    };
    *backend_id = 0;
    assert!(
        CapabilityProbeLease::from_probe(ScenarioCapability::Gpu, GPU_PROBE_ID, zero_backend, ())
            .unwrap_err()
            .contains("backend ID")
    );

    let mut no_attempts = gpu_facts();
    let CapabilityProbeFacts::Gpu {
        selection_attempt_count,
        ..
    } = &mut no_attempts
    else {
        unreachable!();
    };
    *selection_attempt_count = 0;
    assert!(
        CapabilityProbeLease::from_probe(ScenarioCapability::Gpu, GPU_PROBE_ID, no_attempts, ())
            .unwrap_err()
            .contains("selection attempt")
    );

    let mut empty_driver = gpu_facts();
    let CapabilityProbeFacts::Gpu { driver, .. } = &mut empty_driver else {
        unreachable!();
    };
    *driver = Some("  ".to_owned());
    assert!(
        CapabilityProbeLease::from_probe(ScenarioCapability::Gpu, GPU_PROBE_ID, empty_driver, ())
            .unwrap_err()
            .contains("must not be empty")
    );
}

#[test]
fn gpu_only_treats_no_adapter_as_unavailable() {
    let unavailable = classify_gpu_error(GpuError::NoAdapter(SelectionFailure::default()));
    assert!(matches!(unavailable, ConcreteProbeResult::Unavailable { .. }));

    for error in [
        GpuError::InvalidBackend("bad backend".to_owned()),
        GpuError::ShaderCompilation("bad shader".to_owned()),
        GpuError::Command("bad command".to_owned()),
    ] {
        assert!(matches!(classify_gpu_error(error), ConcreteProbeResult::Failed { .. }));
    }
}

#[test]
fn unix_editor_host_probe_distinguishes_absence_from_malformed_observation() {
    let unavailable = unix_editor_host_probe_for(false, "windows", "x86_64");
    let ConcreteProbeResult::Unavailable { reason } = unavailable else {
        panic!("a non-Unix host must be unavailable");
    };
    assert!(reason.contains("windows/x86_64"));

    assert_failed(
        unix_editor_host_probe_for(true, "", "aarch64"),
        "empty operating-system",
    );
    assert_failed(unix_editor_host_probe_for(true, "macos", " "), "empty operating-system");
}

#[test]
fn unix_editor_host_probe_retains_the_exact_host_observation() {
    let result = unix_editor_host_probe_for(true, "macos", "aarch64");
    let ConcreteProbeResult::Available { facts, owner } = result else {
        panic!("a valid Unix observation must be available");
    };
    assert_eq!(
        facts,
        CapabilityProbeFacts::UnixEditorHost {
            operating_system: "macos".to_owned(),
            architecture: "aarch64".to_owned(),
        }
    );
    assert_eq!(owner, ("macos".to_owned(), "aarch64".to_owned()));

    let lease =
        CapabilityProbeLease::from_unix_editor_host_probe(UNIX_EDITOR_HOST_PROBE_ID, facts, owner.0, owner.1).unwrap();
    assert_eq!(
        lease.unix_editor_host().unwrap(),
        ("macos".to_owned(), "aarch64".to_owned())
    );
}

#[test]
fn native_ffi_lookup_link_and_abi_faults_are_failed() {
    assert_failed(
        native_ffi_probe_from_lookup(Err("lookup defect".to_owned()), || {
            panic!("path must not be read after lookup failure")
        }),
        "lookup defect",
    );
    assert_failed(
        native_ffi_probe_from_lookup(Ok(None), || panic!("path must not be read after missing symbol")),
        NATIVE_FFI_SYMBOL,
    );
    assert_failed(
        native_ffi_probe_from_lookup(Ok(Some(wrong_marker)), || {
            panic!("path must not be read after ABI mismatch")
        }),
        "ABI marker mismatch",
    );
}

#[test]
fn native_ffi_available_result_keeps_exact_marker_and_path() {
    let executable = std::env::temp_dir().join("acacia-acceptance-host");
    let result = native_ffi_probe_from_lookup(Ok(Some(matching_marker)), || Ok(executable.clone()));
    let ConcreteProbeResult::Available { facts, owner } = result else {
        panic!("matching marker must be available");
    };
    assert_eq!(owner(), acacia_script_cs::host_marker::ACACIA_FFI_ABI_VERSION);
    assert_eq!(
        facts,
        CapabilityProbeFacts::NativeFfi {
            library_path: executable,
            loaded_symbol: NATIVE_FFI_SYMBOL.to_owned(),
            abi_marker: acacia_script_cs::host_marker::ACACIA_FFI_ABI_VERSION,
        }
    );
}

#[test]
fn native_ffi_facts_reject_a_different_abi_marker() {
    let error = CapabilityProbeLease::from_probe(
        ScenarioCapability::NativeFfi,
        NATIVE_FFI_PROBE_ID,
        CapabilityProbeFacts::NativeFfi {
            library_path: std::env::temp_dir().join("acacia-acceptance-host"),
            loaded_symbol: NATIVE_FFI_SYMBOL.to_owned(),
            abi_marker: 0,
        },
        matching_marker as NativeFfiMarker,
    )
    .unwrap_err();
    assert!(error.contains("ABI marker"));
}

#[test]
fn dotnet_discovery_not_found_is_unavailable_but_other_faults_fail() {
    let unavailable = dotnet_probe_from_discovery(
        Err(HostfxrError::NotFound("missing".to_owned())),
        |_| panic!("canonicalization must not run"),
        |_| Ok(Cell::new(0_u32)),
    );
    assert!(matches!(unavailable, ConcreteProbeResult::Unavailable { .. }));

    for error in [
        HostfxrError::LoadFailed("bad image".to_owned()),
        HostfxrError::SymbolNotFound {
            symbol: "hostfxr_init".to_owned(),
            reason: "absent".to_owned(),
        },
        HostfxrError::InitFailed(-1),
        HostfxrError::DelegateFailed(-2),
    ] {
        assert_failed(
            dotnet_probe_from_discovery(
                Err(error),
                |_| panic!("canonicalization must not run"),
                |_| Ok(Cell::new(0_u32)),
            ),
            "discovery failed",
        );
    }
}

#[test]
fn dotnet_load_faults_are_failed_even_if_reported_as_not_found() {
    let canonical = hostfxr_path("10.0.1");
    for error in [
        HostfxrError::NotFound("vanished".to_owned()),
        HostfxrError::LoadFailed("bad image".to_owned()),
        HostfxrError::SymbolNotFound {
            symbol: "hostfxr_init".to_owned(),
            reason: "absent".to_owned(),
        },
        HostfxrError::InitFailed(-1),
        HostfxrError::DelegateFailed(-2),
    ] {
        assert_failed(
            dotnet_probe_from_discovery(
                Ok(PathBuf::from("discovered-hostfxr")),
                |_| Ok(canonical.clone()),
                |_| Err::<Cell<u32>, _>(error),
            ),
            "could not be loaded",
        );
    }
}

#[test]
fn dotnet_success_retains_canonical_path_version_and_owner() {
    let canonical = hostfxr_path("10.0.1");
    let result = dotnet_probe_from_discovery(
        Ok(PathBuf::from("discovered-hostfxr")),
        |_| Ok(canonical.clone()),
        |loaded_path| {
            assert_eq!(loaded_path, canonical);
            Ok(Cell::new(31_u32))
        },
    );
    let ConcreteProbeResult::Available { facts, owner } = result else {
        panic!("valid canonical hostfxr must be available");
    };
    assert_eq!(owner.get(), 31);
    assert_eq!(
        facts,
        CapabilityProbeFacts::Dotnet {
            host_path: canonical,
            runtime_version: "10.0.1".to_owned(),
        }
    );
}

#[test]
fn dotnet_version_requires_exact_host_fxr_layout() {
    assert_eq!(hostfxr_runtime_version(&hostfxr_path("10.0.1")).unwrap(), "10.0.1");
    assert!(
        hostfxr_runtime_version(Path::new("host/fxr/10.0.1/libhostfxr.so"))
            .unwrap_err()
            .contains("not absolute")
    );
    let wrong_hierarchy = std::env::temp_dir()
        .join("dotnet")
        .join("runtime")
        .join("fxr")
        .join("10.0.1")
        .join(hostfxr_library_name());
    assert!(
        hostfxr_runtime_version(&wrong_hierarchy)
            .unwrap_err()
            .contains("outside `host/fxr/<version>`")
    );
    assert!(
        hostfxr_runtime_version(&hostfxr_path("10.0.1").with_file_name("not-hostfxr"))
            .unwrap_err()
            .contains("expected")
    );
}

#[test]
fn collector_probes_each_requested_supported_capability_once() {
    let requirements = [
        RunnerCapability {
            capability: ScenarioCapability::UnixEditorHost,
            environment_variable: "TEST_UNIX_EDITOR_HOST",
            required_value: "1",
        },
        RunnerCapability {
            capability: ScenarioCapability::Dotnet,
            environment_variable: "TEST_DOTNET",
            required_value: "1",
        },
        RunnerCapability {
            capability: ScenarioCapability::Gpu,
            environment_variable: "TEST_GPU",
            required_value: "1",
        },
        RunnerCapability {
            capability: ScenarioCapability::NativeFfi,
            environment_variable: "TEST_NATIVE_FFI",
            required_value: "1",
        },
        RunnerCapability {
            capability: ScenarioCapability::Gpu,
            environment_variable: "TEST_GPU_DUPLICATE",
            required_value: "1",
        },
    ];
    let mut calls = Vec::new();
    let registry = collect_host_capability_probes_with(
        &requirements,
        ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Headless),
        |capability, _, registry| {
            calls.push(capability);
            match capability {
                ScenarioCapability::Gpu => registry.register_available(CapabilityProbeLease::from_probe(
                    capability,
                    GPU_PROBE_ID,
                    gpu_facts(),
                    Cell::new(1_u32),
                )?),
                ScenarioCapability::UnixEditorHost => {
                    registry.register_available(CapabilityProbeLease::from_unix_editor_host_probe(
                        UNIX_EDITOR_HOST_PROBE_ID,
                        CapabilityProbeFacts::UnixEditorHost {
                            operating_system: "macos".to_owned(),
                            architecture: "aarch64".to_owned(),
                        },
                        "macos".to_owned(),
                        "aarch64".to_owned(),
                    )?)
                }
                ScenarioCapability::NativeFfi => registry.register_available(CapabilityProbeLease::from_probe(
                    capability,
                    NATIVE_FFI_PROBE_ID,
                    CapabilityProbeFacts::NativeFfi {
                        library_path: std::env::temp_dir().join("acceptance-host"),
                        loaded_symbol: NATIVE_FFI_SYMBOL.to_owned(),
                        abi_marker: acacia_script_cs::host_marker::ACACIA_FFI_ABI_VERSION,
                    },
                    matching_marker as NativeFfiMarker,
                )?),
                ScenarioCapability::Dotnet => registry.register_available(CapabilityProbeLease::from_probe(
                    capability,
                    DOTNET_PROBE_ID,
                    CapabilityProbeFacts::Dotnet {
                        host_path: hostfxr_path("10.0.1"),
                        runtime_version: "10.0.1".to_owned(),
                    },
                    Cell::new(3_u32),
                )?),
                ScenarioCapability::CompleteDescendantContainment
                | ScenarioCapability::Nativeaot
                | ScenarioCapability::AndroidToolchain
                | ScenarioCapability::BareToolchain
                | ScenarioCapability::WebToolchain
                | ScenarioCapability::TargetDevice => {
                    panic!("unsupported capability must be rejected before dispatch")
                }
            }
        },
    )
    .unwrap();
    assert_eq!(
        calls,
        vec![
            ScenarioCapability::Gpu,
            ScenarioCapability::UnixEditorHost,
            ScenarioCapability::NativeFfi,
            ScenarioCapability::Dotnet,
        ]
    );

    let summary = preflight_runner_capability_values(&requirements, &registry, |_| Some("1".into()));
    assert!(
        summary
            .outcomes()
            .iter()
            .all(|outcome| matches!(outcome, CapabilityPreflightOutcome::Available { .. }))
    );
}

#[test]
fn current_host_editor_probe_reports_a_typed_host_decision() {
    let requirement = RunnerCapability {
        capability: ScenarioCapability::UnixEditorHost,
        environment_variable: UNIX_EDITOR_HOST_CAPABILITY_ENV,
        required_value: "1",
    };
    let registry = collect_host_capability_probes(
        &[requirement],
        ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Editor),
    )
    .unwrap();
    let summary = preflight_runner_capability_values(&[requirement], &registry, |_| Some("1".into()));
    if cfg!(unix) {
        let CapabilityPreflightOutcome::Available { probe, .. } = &summary.outcomes()[0] else {
            panic!("the current Unix host must retain an available editor-host lease");
        };
        assert_eq!(
            probe.unix_editor_host().unwrap(),
            (std::env::consts::OS.to_owned(), std::env::consts::ARCH.to_owned())
        );
    } else {
        assert!(matches!(
            &summary.outcomes()[0],
            CapabilityPreflightOutcome::Unavailable { .. }
        ));
    }
}

#[test]
fn empty_collector_produces_an_empty_registry() {
    let registry = collect_host_capability_probes_with(
        &[],
        ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Headless),
        |_, _, _| panic!("empty collection must not probe"),
    )
    .unwrap();
    assert_eq!(registry, CapabilityProbeRegistry::default());
}

#[test]
fn current_process_native_ffi_probe_resolves_and_retains_exported_marker() {
    let requirement = RunnerCapability {
        capability: ScenarioCapability::NativeFfi,
        environment_variable: "TEST_NATIVE_FFI",
        required_value: "1",
    };
    let registry = collect_host_capability_probes(
        &[requirement],
        ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Managed),
    )
    .unwrap();
    let summary = preflight_runner_capability_values(&[requirement], &registry, |_| Some("1".into()));
    let CapabilityPreflightOutcome::Available { probe, .. } = &summary.outcomes()[0] else {
        panic!("current-process native FFI marker must be available");
    };
    let CapabilityProbeFacts::NativeFfi {
        library_path,
        loaded_symbol,
        abi_marker,
    } = probe.facts()
    else {
        panic!("native FFI probe must retain native FFI facts");
    };
    assert!(library_path.is_absolute());
    assert_eq!(library_path, &std::env::current_exe().unwrap().canonicalize().unwrap());
    assert_eq!(loaded_symbol, NATIVE_FFI_SYMBOL);
    assert_eq!(*abi_marker, acacia_script_cs::host_marker::ACACIA_FFI_ABI_VERSION);
    let marker = probe.native_ffi_marker().unwrap();
    assert_eq!(marker(), acacia_script_cs::host_marker::ACACIA_FFI_ABI_VERSION);
}

#[test]
fn register_web_toolchain_probe_records_unavailability_and_capability() {
    let mut registry = CapabilityProbeRegistry::default();
    register_web_toolchain_probe(
        &mut registry,
        ConcreteProbeResult::Unavailable {
            reason: "clang missing".to_owned(),
        },
    )
    .unwrap();

    let requirement = RunnerCapability {
        capability: ScenarioCapability::WebToolchain,
        environment_variable: "TEST_WEB_TOOLCHAIN",
        required_value: "1",
    };
    let summary = preflight_runner_capability_values(&[requirement], &registry, |_| Some("1".into()));
    assert!(matches!(
        summary.outcomes(),
        [CapabilityPreflightOutcome::Unavailable {
            reason: crate::CapabilityPreflightReason::ProbeUnavailable { reason, .. },
            ..
        }] if reason == "clang missing"
    ));

    let lease = CapabilityProbeLease::from_unix_editor_host_probe(
        UNIX_EDITOR_HOST_PROBE_ID,
        CapabilityProbeFacts::UnixEditorHost {
            operating_system: "linux".to_owned(),
            architecture: "x86_64".to_owned(),
        },
        "linux".to_owned(),
        "x86_64".to_owned(),
    )
    .unwrap();
    assert_eq!(lease.capability(), ScenarioCapability::UnixEditorHost);
}
