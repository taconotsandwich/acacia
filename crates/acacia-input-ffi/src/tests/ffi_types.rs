use crate::ffi_types::{FfiActionEvent, FfiActionPhase, FfiIntentEntry};
use std::mem;

#[test]
fn ffi_action_phase_size() {
    assert_eq!(mem::size_of::<FfiActionPhase>(), 1);
}

#[test]
fn ffi_action_event_size() {
    assert_eq!(mem::size_of::<FfiActionEvent>(), 88);
    assert_eq!(mem::align_of::<FfiActionEvent>(), 8);
}

#[test]
fn ffi_intent_entry_size() {
    assert_eq!(mem::size_of::<FfiIntentEntry>(), 104);
    assert_eq!(mem::align_of::<FfiIntentEntry>(), 8);
}
