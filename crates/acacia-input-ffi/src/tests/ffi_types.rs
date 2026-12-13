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

#[test]
fn every_input_export_is_registered() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let missing =
        acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports(&source, &crate::DOMAIN_FFI_EXPORTS)
            .unwrap();
    assert!(missing.is_empty(), "unregistered input exports: {missing:?}");
}
