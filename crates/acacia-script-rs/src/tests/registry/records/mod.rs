//! Persisted metadata discriminants and callback status conventions.

use super::*;

#[test]
fn abi_revision_is_pinned() {
    assert_eq!(SCRIPT_ABI_REVISION, 0x10AD_ED14);
}

#[test]
fn claim_axis_constants_are_pinned_and_dense() {
    // The axis values are wire data (a plugin bakes them into its claims), so
    // they are pinned like discriminants: dense from zero, count one past the
    // last. Reordering any of these is an ABI break.
    assert_eq!(CLAIM_AXIS_COMPONENT_READ, 0);
    assert_eq!(CLAIM_AXIS_COMPONENT_WRITE, 1);
    assert_eq!(CLAIM_AXIS_RESOURCE_READ, 2);
    assert_eq!(CLAIM_AXIS_RESOURCE_WRITE, 3);
    assert_eq!(CLAIM_AXIS_EVENT_READ, 4);
    assert_eq!(CLAIM_AXIS_COUNT, 5);
}

#[test]
fn deserialize_status_ok_is_zero() {
    assert_eq!(DeserializeStatus::OK, DeserializeStatus(0));
    assert!(DeserializeStatus::OK.is_ok());
    assert!(!DeserializeStatus(1).is_ok());
}

#[test]
fn an_undeclared_access_axis_is_an_empty_slice() {
    // Declaring nothing on an axis is the empty list, which the record holds
    // directly - there is no null span to distinguish from it.
    let empty: AccessList = &[];
    assert!(empty.is_empty());
}
