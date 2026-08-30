use super::*;
use std::mem;

#[test]
fn script_slot_is_24_bytes() {
    assert_eq!(mem::size_of::<ScriptSlot>(), 24);
}

#[test]
fn script_slot_field_offsets_are_pinned() {
    // `#[repr(C)]` plus a hand-written `_pad` makes this layout a contract,
    // and the total size alone does not police it: widening `callback_mask`
    // by a byte while shrinking `_pad` by two would still round back up to
    // 24. Pin the offsets, and pin that `_pad` runs to the very end so the
    // struct carries no implicit padding a wholesale copy would leave
    // uninitialised.
    assert_eq!(mem::offset_of!(ScriptSlot, gc_handle), 0);
    assert_eq!(mem::offset_of!(ScriptSlot, entity_bits), 8);
    assert_eq!(mem::offset_of!(ScriptSlot, callback_mask), 16);
    assert_eq!(mem::offset_of!(ScriptSlot, enabled), 18);
    assert_eq!(mem::offset_of!(ScriptSlot, started), 19);
    assert_eq!(mem::offset_of!(ScriptSlot, _pad), 20);
    // The mask is read and written as a whole `u16`, so its offset has to be
    // a multiple of the type's alignment.
    assert_eq!(
        mem::offset_of!(ScriptSlot, callback_mask) % mem::align_of::<u16>(),
        0,
    );
    let slot = ScriptSlot::new(GCHandle(0), 0, CallbackMask::NONE);
    assert_eq!(
        mem::offset_of!(ScriptSlot, _pad) + mem::size_of_val(&slot._pad),
        mem::size_of::<ScriptSlot>(),
    );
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
