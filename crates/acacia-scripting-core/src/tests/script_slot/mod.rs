use super::*;
use std::mem;

#[test]
fn script_slot_is_24_bytes() {
    assert_eq!(mem::size_of::<ScriptSlot>(), 24);
}

#[test]
fn script_slot_alignment_is_8() {
    assert_eq!(mem::align_of::<ScriptSlot>(), 8);
}

#[test]
fn script_slot_new_defaults() {
    let slot = ScriptSlot::new(GCHandle(42), 0x0001_0000_0005, CallbackMask(0x03));
    assert_eq!(slot.gc_handle, 42);
    assert_eq!(slot.entity_bits, 0x0001_0000_0005);
    assert_eq!(slot.callback_mask, 0x03);
    assert!(slot.is_enabled());
    assert!(!slot.is_started());
}

#[test]
fn script_slot_is_copy() {
    let a = ScriptSlot::new(GCHandle(1), 0, CallbackMask(0));
    let b = a;
    assert_eq!(a.gc_handle, b.gc_handle);
}

#[test]
fn neutralized_clone_drops_handle_keeps_mask_and_enabled() {
    let mut slot = ScriptSlot::new(GCHandle(0xDEAD), 0x0001_0000_0007, CallbackMask(0x05));
    slot.started = 1;
    let neutral = slot.neutralized_clone();

    assert_eq!(neutral.gc_handle, 0, "managed handle must not be aliased");
    assert_eq!(neutral.started, 0, "clone has not started");
    assert_eq!(neutral.callback_mask, 0x05, "callback mask carries over");
    assert_eq!(neutral.entity_bits, slot.entity_bits, "entity bits copied");
    assert!(neutral.is_enabled(), "enabled state carries over");

    // Disabled source clones as disabled.
    slot.enabled = 0;
    assert!(!slot.neutralized_clone().is_enabled());
}

#[test]
fn script_slot_mask_accessor() {
    let slot = ScriptSlot::new(
        GCHandle(1),
        0,
        CallbackMask(CallbackMask::CB_UPDATE | CallbackMask::CB_LATE),
    );
    assert!(slot.mask().has(CallbackMask::CB_UPDATE));
    assert!(slot.mask().has(CallbackMask::CB_LATE));
    assert!(!slot.mask().has(CallbackMask::CB_START));
}
