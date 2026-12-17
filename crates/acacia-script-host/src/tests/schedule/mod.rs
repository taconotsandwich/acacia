use super::*;

#[test]
fn namespace_is_disjoint_ascii() {
    assert_eq!(&NATIVE_SCRIPT_NODE_NAMESPACE.to_be_bytes(), b"ACRSRUNR");
}

#[test]
fn runner_keys_are_stable_and_distinct() {
    let keys = [
        native_script_update_key(),
        native_script_fixed_update_key(),
        native_script_late_update_key(),
    ];
    for (i, a) in keys.iter().enumerate() {
        for b in &keys[i + 1..] {
            assert_ne!(a, b, "runner node keys must be distinct");
        }
    }
    assert_eq!(
        native_script_update_key(),
        ScheduleNodeKey::new(NATIVE_SCRIPT_NODE_NAMESPACE, 0),
    );
    assert_eq!(
        native_script_fixed_update_key(),
        ScheduleNodeKey::new(NATIVE_SCRIPT_NODE_NAMESPACE, 1),
    );
    assert_eq!(
        native_script_late_update_key(),
        ScheduleNodeKey::new(NATIVE_SCRIPT_NODE_NAMESPACE, 2),
    );
}

#[test]
fn runner_phases_match_the_managed_intra_frame_order() {
    // FixedUpdate before Update before LateUpdate: the engine phase order the
    // runner semantics (first-Fixed-next-frame, first-Late-same-frame) rely
    // on, mirroring the managed lifecycle graph's phase placement.
    assert!(NATIVE_SCRIPT_FIXED_UPDATE_PHASE < NATIVE_SCRIPT_UPDATE_PHASE);
    assert!(NATIVE_SCRIPT_UPDATE_PHASE < NATIVE_SCRIPT_LATE_UPDATE_PHASE);
}
