use std::{cell::Cell, rc::Rc};

use super::*;
use crate::{
    executable_artifact::ExecutableFileIdentity,
    host_probe::{
        COMPLETE_DESCENDANT_CONTAINMENT_CAPABILITY_ENV, DOTNET_CAPABILITY_ENV, GPU_CAPABILITY_ENV,
        NATIVE_FFI_CAPABILITY_ENV, TARGET_DEVICE_CAPABILITY_ENV,
    },
};

fn requirement(capability: ScenarioCapability, environment_variable: &'static str) -> RunnerCapability {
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
            device_class: acacia_rhi::DeviceClass::Integrated,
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
    acacia_script_cs::host_marker::ACACIA_FFI_ABI_VERSION
}

fn native_ffi_lease() -> CapabilityProbeLease {
    CapabilityProbeLease::from_native_ffi_probe(
        "main-program-marker",
        CapabilityProbeFacts::NativeFfi {
            library_path: std::env::temp_dir().join("acacia-acceptance-host"),
            loaded_symbol: "acacia_ffi_main_program_marker".to_owned(),
            abi_marker: acacia_script_cs::host_marker::ACACIA_FFI_ABI_VERSION,
        },
        matching_marker,
    )
    .unwrap()
}

fn android_owner(root: &std::path::Path) -> AndroidToolchainOwner {
    let rustc = root.join("rust/bin/rustc");
    let cargo = root.join("rust/bin/cargo");
    let ndk_bin = root.join("sdk/ndk/26.1/toolchains/llvm/prebuilt/host/bin");
    AndroidToolchainOwner::from_observed(
        root.join("sdk"),
        root.join("sdk/ndk/26.1"),
        ndk_bin.clone(),
        observed_identity(rustc),
        observed_identity(cargo),
        AndroidNdkExecutableIdentities::new(
            observed_identity(ndk_bin.join("aarch64-linux-android26-clang")),
            observed_identity(ndk_bin.join("aarch64-linux-android26-clang++")),
            observed_identity(ndk_bin.join("clang")),
            observed_identity(ndk_bin.join("clang++")),
            observed_identity(ndk_bin.join("ld.lld")),
            observed_identity(ndk_bin.join("llvm-ar")),
        ),
        root.join("rust/lib/rustlib/aarch64-linux-android/lib"),
    )
    .unwrap()
}

fn web_owner(root: &std::path::Path) -> WebToolchainOwner {
    web_owner_with_c_compiler(root, b"reviewed tool identity")
}

fn web_owner_with_c_compiler(root: &std::path::Path, c_compiler_bytes: &[u8]) -> WebToolchainOwner {
    WebToolchainOwner::from_observed(
        observed_identity(root.join("rust/bin/rustc")),
        observed_identity(root.join("rust/bin/cargo")),
        observed_identity(root.join("rust/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld")),
        ExecutableFileIdentity::from_observed_bytes(root.join("clang/bin/clang-23"), c_compiler_bytes).unwrap(),
        root.join("rust/lib/rustlib/wasm32-unknown-unknown/lib"),
    )
    .unwrap()
}

fn observed_identity(path: std::path::PathBuf) -> ExecutableFileIdentity {
    ExecutableFileIdentity::from_observed_bytes(path, b"reviewed tool identity").unwrap()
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
        .register_unavailable(ScenarioCapability::NativeFfi, "native-loader", "library was not found")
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
    assert_eq!(summary.clone().require_available().unwrap_err().summary(), &summary);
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
    assert!(
        probes
            .register_failed(ScenarioCapability::Gpu, "second", "must not replace")
            .unwrap_err()
            .contains("more than one")
    );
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
    assert_eq!(first(), acacia_script_cs::host_marker::ACACIA_FFI_ABI_VERSION);
}

#[test]
fn platform_toolchain_leases_require_facts_that_exactly_match_their_owners() {
    let root = std::env::temp_dir().join("acacia-platform-lease-facts");
    let owner = android_owner(&root);
    let error = CapabilityProbeLease::from_android_toolchain_probe(
        "android-build-toolchain",
        CapabilityProbeFacts::AndroidToolchain {
            sdk_root: root.join("different-sdk"),
            ndk_root: owner.ndk_root().to_path_buf(),
            rustc_path: owner.rustc_path().to_path_buf(),
            target: "aarch64-linux-android".to_owned(),
        },
        owner,
    )
    .unwrap_err();
    assert!(error.contains("do not exactly describe"));

    let owner = android_owner(&root);
    let error = CapabilityProbeLease::from_android_toolchain_probe(
        "android-wrong-rust-target",
        CapabilityProbeFacts::AndroidToolchain {
            sdk_root: owner.sdk_root().to_path_buf(),
            ndk_root: owner.ndk_root().to_path_buf(),
            rustc_path: owner.rustc_path().to_path_buf(),
            target: "x86_64-linux-android".to_owned(),
        },
        owner,
    )
    .unwrap_err();
    assert!(error.contains("must be `aarch64-linux-android`"));

    let web = web_owner(&root);
    let error = CapabilityProbeLease::from_web_toolchain_probe(
        "web-rust-toolchain",
        CapabilityProbeFacts::WebToolchain {
            rustc_path: root.join("different-rustc"),
            target: "wasm32-unknown-unknown".to_owned(),
        },
        web,
    )
    .unwrap_err();
    assert!(error.contains("do not exactly describe"));
}

#[test]
fn platform_toolchain_accessors_retain_owner_identity_across_lease_clones() {
    let root = std::env::temp_dir().join("acacia-platform-lease-owner");
    let android_owner = android_owner(&root);
    let android = CapabilityProbeLease::from_android_toolchain_probe(
        "android-build-toolchain",
        CapabilityProbeFacts::AndroidToolchain {
            sdk_root: android_owner.sdk_root().to_path_buf(),
            ndk_root: android_owner.ndk_root().to_path_buf(),
            rustc_path: android_owner.rustc_path().to_path_buf(),
            target: "aarch64-linux-android".to_owned(),
        },
        android_owner,
    )
    .unwrap();
    let android_clone = android.clone();
    assert!(Rc::ptr_eq(
        &android.android_toolchain().unwrap(),
        &android_clone.android_toolchain().unwrap()
    ));

    let web_owner = web_owner(&root);
    let web = CapabilityProbeLease::from_web_toolchain_probe(
        "web-rust-toolchain",
        CapabilityProbeFacts::WebToolchain {
            rustc_path: web_owner.rustc_path().to_path_buf(),
            target: "wasm32-unknown-unknown".to_owned(),
        },
        web_owner,
    )
    .unwrap();
    let web_clone = web.clone();
    assert!(Rc::ptr_eq(
        &web.web_toolchain().unwrap(),
        &web_clone.web_toolchain().unwrap()
    ));
}

#[test]
fn web_toolchain_tokens_name_the_retained_c_compiler() {
    let root = std::env::temp_dir().join("acacia-web-lease-c-compiler");
    let owner = web_owner(&root);
    let other = web_owner_with_c_compiler(&root, b"another clang build");
    assert_eq!(owner.c_compiler_path(), root.join("clang/bin/clang-23"));
    // The owners differ only in the C compiler's bytes.
    assert_ne!(
        owner.executable_identity_token().unwrap(),
        other.executable_identity_token().unwrap()
    );
    let wasm_bindgen = observed_identity(root.join("cache/wasm-bindgen"));
    assert_ne!(
        owner
            .executable_identity_token_with_wasm_bindgen(&wasm_bindgen)
            .unwrap(),
        other
            .executable_identity_token_with_wasm_bindgen(&wasm_bindgen)
            .unwrap()
    );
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
    let missing = preflight_runner_capability_values(&target_device, &CapabilityProbeRegistry::default(), |_| None);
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
    let failed = preflight_runner_capability_values(&target_device, &failed_probe, |_| Some("1".into()));
    assert_eq!(failed.status(), CapabilityPreflightStatus::Failed);
    assert!(!failed.qualifies_execution());
}

#[test]
fn runner_declaration_can_be_rejected_before_capability_collection() {
    let gpu = requirement(ScenarioCapability::Gpu, GPU_CAPABILITY_ENV);
    assert_eq!(
        validate_runner_capability_declaration_value(gpu, None),
        Err(CapabilityPreflightReason::RunnerDeclarationMissing {
            environment_variable: GPU_CAPABILITY_ENV,
            required_value: "1",
        })
    );
    assert_eq!(
        validate_runner_capability_declaration_value(gpu, Some("0".into())),
        Err(CapabilityPreflightReason::RunnerDeclarationMalformed {
            environment_variable: GPU_CAPABILITY_ENV,
            required_value: "1",
            actual_value: "0".to_owned(),
        })
    );
    assert_eq!(
        validate_runner_capability_declaration_value(gpu, Some("1".into())),
        Ok(())
    );
}

fn no_containment_backend_facts() -> CompleteDescendantContainmentFacts {
    CompleteDescendantContainmentFacts::new(
        acacia_process_supervisor::ProcessContainmentGuarantee::CompleteDescendantTree,
        None,
        ProcessContainmentBackend::Unsupported,
        COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID,
    )
    .unwrap()
}

#[test]
fn unix_process_group_yields_an_available_lease_that_revalidates() {
    let observed = Rc::new(Cell::new(Some(
        acacia_process_supervisor::ProcessContainmentGuarantee::ProcessGroupOnly,
    )));
    let lease_observation = Rc::clone(&observed);
    let lease =
        CapabilityProbeLease::complete_descendant_containment_for_test("complete-descendant-containment", move || {
            lease_observation.get()
        });

    assert!(lease.validate_complete_descendant_containment().is_ok());
    let CapabilityProbeFacts::CompleteDescendantContainment(facts) = lease.facts() else {
        panic!("containment lease must retain typed facts");
    };
    assert_eq!(
        facts.expected(),
        acacia_process_supervisor::ProcessContainmentGuarantee::ProcessGroupOnly
    );
    assert_eq!(
        facts.observed(),
        Some(acacia_process_supervisor::ProcessContainmentGuarantee::ProcessGroupOnly)
    );
    assert_eq!(facts.backend(), ProcessContainmentBackend::UnixProcessGroup);

    let mut probes = CapabilityProbeRegistry::default();
    probes.register_available(lease).unwrap();
    let requirement = requirement(
        ScenarioCapability::CompleteDescendantContainment,
        COMPLETE_DESCENDANT_CONTAINMENT_CAPABILITY_ENV,
    );
    let summary = preflight_runner_capability_values(&[requirement], &probes, |_| Some("1".into()));
    assert_eq!(summary.status(), CapabilityPreflightStatus::Available);
}

#[test]
fn no_containment_backend_is_typed_unavailable() {
    let requirement = requirement(
        ScenarioCapability::CompleteDescendantContainment,
        COMPLETE_DESCENDANT_CONTAINMENT_CAPABILITY_ENV,
    );
    let facts = no_containment_backend_facts();
    let mut probes = CapabilityProbeRegistry::default();
    probes
        .register_insufficient_guarantee("complete-descendant-containment", facts.clone())
        .unwrap();

    let summary = preflight_runner_capability_values(&[requirement], &probes, |_| Some("1".into()));

    assert_eq!(summary.status(), CapabilityPreflightStatus::Unavailable);
    assert!(matches!(
        summary.outcomes(),
        [CapabilityPreflightOutcome::Unavailable {
            reason: CapabilityPreflightReason::InsufficientGuarantee {
                probe_id,
                facts: observed,
            },
            ..
        }] if probe_id == "complete-descendant-containment" && observed == &facts
    ));
}

#[test]
fn declared_containment_with_missing_probe_is_failed_not_available_or_skipped() {
    let requirement = requirement(
        ScenarioCapability::CompleteDescendantContainment,
        COMPLETE_DESCENDANT_CONTAINMENT_CAPABILITY_ENV,
    );
    let summary = preflight_runner_capability_values(&[requirement], &CapabilityProbeRegistry::default(), |_| {
        Some("1".into())
    });

    assert_eq!(summary.status(), CapabilityPreflightStatus::Failed);
    assert!(matches!(
        summary.outcomes(),
        [CapabilityPreflightOutcome::Failed {
            reason: CapabilityPreflightReason::ProbeResultMissing,
            ..
        }]
    ));
}

#[test]
fn malformed_containment_declaration_fails_before_a_no_backend_probe_can_count() {
    let requirement = requirement(
        ScenarioCapability::CompleteDescendantContainment,
        COMPLETE_DESCENDANT_CONTAINMENT_CAPABILITY_ENV,
    );
    let mut probes = CapabilityProbeRegistry::default();
    probes
        .register_insufficient_guarantee("complete-descendant-containment", no_containment_backend_facts())
        .unwrap();
    let summary = preflight_runner_capability_values(&[requirement], &probes, |_| Some("true".into()));

    assert_eq!(summary.status(), CapabilityPreflightStatus::Failed);
    assert!(matches!(
        summary.outcomes(),
        [CapabilityPreflightOutcome::Failed {
            reason: CapabilityPreflightReason::RunnerDeclarationMalformed {
                actual_value,
                ..
            },
            ..
        }] if actual_value == "true"
    ));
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
