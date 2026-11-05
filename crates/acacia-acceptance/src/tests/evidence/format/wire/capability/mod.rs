use super::*;
use crate::{
    COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID, CompleteDescendantContainmentFacts,
    ProcessContainmentBackend, ProcessContainmentGuarantee,
};

#[test]
fn android_wire_facts_encode_only_sdk_ndk_and_rust_target_inputs() {
    let root = std::env::temp_dir().join("acacia-android-wire-facts");
    let facts = CapabilityProbeFacts::AndroidToolchain {
        sdk_root: root.join("sdk"),
        ndk_root: root.join("sdk/ndk/26.1"),
        rustc_path: root.join("rust/bin/rustc"),
        target: "aarch64-linux-android".to_owned(),
    };
    let wire = WireCapabilityFacts::from_facts(&facts).unwrap();
    wire.validate().unwrap();
    let value = serde_json::to_value(&wire).unwrap();
    let object = value.as_object().unwrap();
    assert_eq!(object.get("kind").unwrap(), "android-toolchain");
    assert_eq!(object.get("target").unwrap(), "aarch64-linux-android");
    assert!(object.contains_key("sdk_root"));
    assert!(object.contains_key("ndk_root"));
    assert!(object.contains_key("rustc_path"));
    assert!(!object.contains_key("java_home"));
}

#[test]
fn android_wire_facts_reject_a_different_rust_target() {
    let facts = WireCapabilityFacts::AndroidToolchain {
        sdk_root: "/android/sdk".to_owned(),
        ndk_root: "/android/sdk/ndk/26.1".to_owned(),
        rustc_path: "/rust/bin/rustc".to_owned(),
        target: "x86_64-linux-android".to_owned(),
    };
    assert_eq!(
        facts.validate().unwrap_err(),
        "Android toolchain target is not aarch64-linux-android"
    );
}

fn insufficient_facts() -> CompleteDescendantContainmentFacts {
    CompleteDescendantContainmentFacts::new(
        ProcessContainmentGuarantee::CompleteDescendantTree,
        None,
        ProcessContainmentBackend::Unsupported,
        COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID,
    )
    .unwrap()
}

#[test]
fn containment_facts_round_trip_with_typed_expected_observed_backend_and_owner() {
    let facts = CapabilityProbeFacts::CompleteDescendantContainment(
        CompleteDescendantContainmentFacts::new(
            ProcessContainmentGuarantee::ProcessGroupOnly,
            Some(ProcessContainmentGuarantee::ProcessGroupOnly),
            ProcessContainmentBackend::UnixProcessGroup,
            COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID,
        )
        .unwrap(),
    );
    let wire = WireCapabilityFacts::from_facts(&facts).unwrap();
    wire.validate().unwrap();

    let value = serde_json::to_value(&wire).unwrap();
    assert_eq!(value["kind"], "complete-descendant-containment");
    assert_eq!(value["expected"], "process-group-only");
    assert_eq!(value["observed"], "process-group-only");
    assert_eq!(value["backend"], "unix-process-group");
    assert_eq!(
        value["owner_identity"],
        COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID
    );
    let decoded: WireCapabilityFacts = serde_json::from_value(value).unwrap();
    assert_eq!(decoded, wire);
}

#[test]
fn insufficient_guarantee_reason_round_trips_without_flattening_facts_into_text() {
    let reason = CapabilityPreflightReason::InsufficientGuarantee {
        probe_id: "complete-descendant-containment".to_owned(),
        facts: insufficient_facts(),
    };
    let wire = WireCapabilityReason::from_reason(&reason);
    wire.validate().unwrap();

    let value = serde_json::to_value(&wire).unwrap();
    assert_eq!(value["kind"], "insufficient-guarantee");
    assert_eq!(value["expected"], "complete-descendant-tree");
    assert_eq!(value["observed"], serde_json::Value::Null);
    assert_eq!(value["backend"], "unsupported");
    assert!(value.get("reason").is_none());
    let decoded: WireCapabilityReason = serde_json::from_value(value).unwrap();
    assert_eq!(decoded, wire);
}
