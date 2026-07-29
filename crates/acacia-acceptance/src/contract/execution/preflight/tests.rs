use std::{cell::Cell, rc::Rc};

use super::*;
use crate::contract::{
    DOTNET_CAPABILITY_ENV, GPU_CAPABILITY_ENV, NATIVE_FFI_CAPABILITY_ENV,
    TARGET_DEVICE_CAPABILITY_ENV,
};

fn requirement(
    capability: ScenarioCapability,
    environment_variable: &'static str,
) -> RunnerCapability {
    RunnerCapability {
        capability,
        environment_variable,
        required_value: "1",
    }
}

fn gpu_lease() -> CapabilityProbeLease {
    CapabilityProbeLease::from_probe(
        ScenarioCapability::Gpu,
        "wgpu-adapter",
        CapabilityProbeFacts::Gpu {
            backend_id: 1,
            backend_name: "metal".to_owned(),
            adapter_backend_index: 0,
            adapter_name: "Metal adapter".to_owned(),
            device_class: acacia_gpu::DeviceClass::Integrated,
            vendor_id: None,
            device_id: None,
            driver: None,
            selection_attempt_count: 1,
        },
        Cell::new(7),
    )
    .unwrap()
}

extern "C" fn matching_marker() -> u32 {
    acacia_script_cs::host_marker::ACACIA_FFI_ABI_V1
}

fn native_ffi_lease() -> CapabilityProbeLease {
    CapabilityProbeLease::from_native_ffi_probe(
        "main-program-marker",
        CapabilityProbeFacts::NativeFfi {
            library_path: std::env::temp_dir().join("acacia-acceptance-host"),
            loaded_symbol: "acacia_ffi_main_program_marker".to_owned(),
            abi_marker: acacia_script_cs::host_marker::ACACIA_FFI_ABI_V1,
        },
        matching_marker,
    )
    .unwrap()
}

#[test]
fn mixed_probe_inventory_preserves_typed_outcomes_and_failure_precedence() {
    let requirements = [
        requirement(ScenarioCapability::Gpu, GPU_CAPABILITY_ENV),
        requirement(ScenarioCapability::NativeFfi, NATIVE_FFI_CAPABILITY_ENV),
        requirement(ScenarioCapability::Dotnet, DOTNET_CAPABILITY_ENV),
    ];
    let mut probes = CapabilityProbeRegistry::default();
    probes.register_available(gpu_lease()).unwrap();
    probes
        .register_unavailable(
            ScenarioCapability::NativeFfi,
            "native-loader",
            "library was not found",
        )
        .unwrap();
    probes
        .register_failed(
            ScenarioCapability::Dotnet,
            "coreclr-host",
            "host returned an invalid version",
        )
        .unwrap();

    let summary = preflight_runner_capability_values(&requirements, &probes, |_| Some("1".into()));
    assert_eq!(summary.status(), CapabilityPreflightStatus::Failed);
    assert!(!summary.qualifies_execution());
    assert_eq!(
        summary
            .outcomes()
            .iter()
            .map(CapabilityPreflightOutcome::status)
            .collect::<Vec<_>>(),
        vec![
            CapabilityPreflightStatus::Available,
            CapabilityPreflightStatus::Unavailable,
            CapabilityPreflightStatus::Failed,
        ]
    );
    let CapabilityPreflightOutcome::Available { probe, .. } = &summary.outcomes()[0] else {
        panic!("GPU must retain its real probe lease");
    };
    assert_eq!(probe.probe_id(), "wgpu-adapter");
    assert_eq!(probe.facts().capability(), ScenarioCapability::Gpu);
    assert_eq!(
        summary.clone().require_available().unwrap_err().summary(),
        &summary
    );
}

#[test]
fn available_registration_requires_matching_closed_facts_and_is_duplicate_safe() {
    let mismatch = CapabilityProbeLease::from_probe(
        ScenarioCapability::NativeFfi,
        "wrong-probe",
        gpu_lease().facts().clone(),
        (),
    )
    .unwrap_err();
    assert!(mismatch.contains("not `native-ffi`"));

    let mut probes = CapabilityProbeRegistry::default();
    probes.register_available(gpu_lease()).unwrap();
    assert!(probes
        .register_failed(ScenarioCapability::Gpu, "second", "must not replace")
        .unwrap_err()
        .contains("more than one"));
    let summary = preflight_runner_capability_values(
        &[requirement(ScenarioCapability::Gpu, GPU_CAPABILITY_ENV)],
        &probes,
        |_| Some("1".into()),
    );
    assert_eq!(summary.status(), CapabilityPreflightStatus::Available);

    let lease = gpu_lease();
    let cloned = lease.clone();
    let first = lease.synthetic_owner().unwrap();
    let second = cloned.synthetic_owner().unwrap();
    assert!(Rc::ptr_eq(&first, &second));
}

#[test]
fn typed_accessors_reject_a_lease_for_a_different_capability() {
    let lease = native_ffi_lease();
    assert!(lease.native_ffi_marker().is_ok());

    let gpu_error = match lease.gpu_device() {
        Ok(_) => panic!("native FFI lease must not expose a GPU device"),
        Err(error) => error,
    };
    assert_eq!(
        gpu_error,
        "capability probe `main-program-marker` leases `native-ffi`, not requested `gpu`"
    );
    let dotnet_error = match lease.hostfxr() {
        Ok(_) => panic!("native FFI lease must not expose hostfxr"),
        Err(error) => error,
    };
    assert_eq!(
        dotnet_error,
        "capability probe `main-program-marker` leases `native-ffi`, not requested `dotnet`"
    );
}

#[test]
fn native_ffi_accessor_preserves_pointer_identity_across_lease_clones() {
    let lease = native_ffi_lease();
    let cloned = lease.clone();
    let first = lease.native_ffi_marker().unwrap();
    let second = cloned.native_ffi_marker().unwrap();
    assert!(Rc::ptr_eq(&first, &second));

    drop(lease);
    drop(cloned);
    assert_eq!(first(), acacia_script_cs::host_marker::ACACIA_FFI_ABI_V1);
}

struct DropOwner {
    drops: Rc<Cell<usize>>,
}

impl Drop for DropOwner {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

#[test]
fn cloned_leases_and_checked_out_handles_retain_the_owner_until_the_last_reference_drops() {
    let drops = Rc::new(Cell::new(0));
    let lease = CapabilityProbeLease::from_probe(
        ScenarioCapability::Gpu,
        "retained-owner",
        gpu_lease().facts().clone(),
        DropOwner {
            drops: Rc::clone(&drops),
        },
    )
    .unwrap();
    let cloned = lease.clone();
    let first = lease.synthetic_owner().unwrap();
    let second = cloned.synthetic_owner().unwrap();
    assert!(Rc::ptr_eq(&first, &second));

    drop(lease);
    drop(cloned);
    drop(first);
    assert_eq!(drops.get(), 0);
    drop(second);
    assert_eq!(drops.get(), 1);
}

#[test]
fn target_device_missing_and_failed_preflights_never_qualify_execution() {
    let target_device = [requirement(
        ScenarioCapability::TargetDevice,
        TARGET_DEVICE_CAPABILITY_ENV,
    )];
    let missing = preflight_runner_capability_values(
        &target_device,
        &CapabilityProbeRegistry::default(),
        |_| None,
    );
    assert_eq!(missing.status(), CapabilityPreflightStatus::Unavailable);
    assert!(!missing.qualifies_execution());

    let mut failed_probe = CapabilityProbeRegistry::default();
    failed_probe
        .register_failed(
            ScenarioCapability::TargetDevice,
            "device-runner",
            "runner handshake failed",
        )
        .unwrap();
    let failed =
        preflight_runner_capability_values(&target_device, &failed_probe, |_| Some("1".into()));
    assert_eq!(failed.status(), CapabilityPreflightStatus::Failed);
    assert!(!failed.qualifies_execution());
}

#[cfg(unix)]
#[test]
fn non_unicode_runner_declaration_is_a_typed_failure() {
    use std::os::unix::ffi::OsStringExt as _;

    let summary = preflight_runner_capability_values(
        &[requirement(ScenarioCapability::Gpu, GPU_CAPABILITY_ENV)],
        &CapabilityProbeRegistry::default(),
        |_| Some(OsString::from_vec(vec![0xff])),
    );
    assert!(matches!(
        summary.outcomes(),
        [CapabilityPreflightOutcome::Failed {
            reason: CapabilityPreflightReason::RunnerDeclarationNotUnicode { .. },
            ..
        }]
    ));
}
