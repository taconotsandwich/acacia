
use super::*;

#[test]
fn android_projection_retains_the_exact_rust_target_inputs() {
    let facts = WireCapabilityFacts::AndroidToolchain {
        sdk_root: "/android/sdk".to_owned(),
        ndk_root: "/android/sdk/ndk/26.1".to_owned(),
        rustc_path: "/rust/bin/rustc".to_owned(),
        target: "aarch64-linux-android".to_owned(),
    };
    assert_eq!(
        capability_facts(&facts),
        QualificationCapabilityFacts::AndroidToolchain {
            sdk_root: "/android/sdk".to_owned(),
            ndk_root: "/android/sdk/ndk/26.1".to_owned(),
            rustc_path: "/rust/bin/rustc".to_owned(),
            target: "aarch64-linux-android".to_owned(),
        }
    );
}

#[test]
fn containment_projection_retains_typed_guarantee_backend_and_owner() {
    let facts = WireCapabilityFacts::CompleteDescendantContainment {
        expected: WireProcessContainmentGuarantee::CompleteDescendantTree,
        observed: Some(WireProcessContainmentGuarantee::ProcessGroupOnly),
        backend: WireProcessContainmentBackend::UnixProcessGroup,
        owner_identity: "acacia-process-supervisor/process-containment".to_owned(),
    };
    assert_eq!(
        capability_facts(&facts),
        QualificationCapabilityFacts::CompleteDescendantContainment {
            expected: ProcessContainmentGuarantee::CompleteDescendantTree,
            observed: Some(ProcessContainmentGuarantee::ProcessGroupOnly),
            backend: ProcessContainmentBackend::UnixProcessGroup,
            owner_identity: "acacia-process-supervisor/process-containment".to_owned(),
        }
    );
}

#[test]
fn insufficient_guarantee_projection_is_not_a_text_only_probe_reason() {
    let reason = WireCapabilityReason::InsufficientGuarantee {
        probe_id: "complete-descendant-containment".to_owned(),
        expected: WireProcessContainmentGuarantee::CompleteDescendantTree,
        observed: None,
        backend: WireProcessContainmentBackend::Unsupported,
        owner_identity: "acacia-process-supervisor/process-containment".to_owned(),
    };
    assert_eq!(
        capability_reason(&reason),
        QualificationCapabilityReason::InsufficientGuarantee {
            probe_id: "complete-descendant-containment".to_owned(),
            expected: ProcessContainmentGuarantee::CompleteDescendantTree,
            observed: None,
            backend: ProcessContainmentBackend::Unsupported,
            owner_identity: "acacia-process-supervisor/process-containment".to_owned(),
        }
    );
}
