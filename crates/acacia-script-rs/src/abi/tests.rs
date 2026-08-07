//! Concrete 64-bit-host pins complementing the target-relative const
//! assertions in the parent module, plus the raw-representation facts the
//! boundary relies on (null callback niche, fn-pointer addresses).

use core::ffi::c_void;
use core::mem::{align_of, size_of};

use super::*;

#[test]
fn abi_revision_is_pinned() {
    assert_eq!(SCRIPT_ABI_REVISION, 0xB7C1_5E43);
}

#[test]
fn symbol_name_is_canonical_and_unversioned() {
    assert_eq!(SCRIPTS_MANIFEST_SYMBOL_STR, "_acacia_scripts");
    assert_eq!(SCRIPTS_MANIFEST_SYMBOL, b"_acacia_scripts\0");
}

#[test]
fn record_size_and_align_pinned() {
    // Concrete pins for the 64-bit host, complementing the target-relative
    // const assertions in the parent module: 32 pointers plus the packed
    // mask/execution_order 8-byte unit.
    assert_eq!(size_of::<ScriptRecord>(), 264);
    assert_eq!(align_of::<ScriptRecord>(), 8);
}

#[test]
fn field_meta_size_and_align_pinned() {
    // (ptr, len, u32, u32): the flags word fills what used to be tail
    // padding, so the 64-bit host size is unchanged at three pointer slots.
    assert_eq!(size_of::<FieldMeta>(), 24);
    assert_eq!(align_of::<FieldMeta>(), 8);
}

#[test]
fn layout_claim_size_and_align_pinned() {
    // An AccessName (two pointers) plus axis/size/align: five pointer slots.
    assert_eq!(size_of::<LayoutClaim>(), 40);
    assert_eq!(align_of::<LayoutClaim>(), 8);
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
fn field_flags_are_a_disjoint_known_set() {
    assert_eq!(FIELD_FLAG_LIST, 1);
    assert_eq!(FIELD_FLAGS_KNOWN, FIELD_FLAG_LIST);
    // Anything outside the known set must be visible as unknown, which is
    // what the registry rejects a manifest on.
    assert_ne!(0b10 & !FIELD_FLAGS_KNOWN, 0);
}

#[test]
fn field_kind_round_trips_through_u32() {
    // Every discriminant `0..=MAX` recovers its variant, and the first
    // out-of-range value is rejected rather than transmuted.
    for raw in 0..=FieldKind::MAX {
        let kind = FieldKind::from_u32(raw).expect("in-range kind");
        assert_eq!(kind as u32, raw);
    }
    assert_eq!(FieldKind::from_u32(FieldKind::MAX + 1), None);
    assert_eq!(FieldKind::Bool as u32, 0);
    assert_eq!(FieldKind::AssetRef as u32, FieldKind::MAX);
}

#[test]
fn manifest_size_and_align_pinned() {
    assert_eq!(size_of::<ScriptManifest>(), 24);
    assert_eq!(align_of::<ScriptManifest>(), 8);
}

#[test]
fn access_list_and_name_size_pinned() {
    assert_eq!(size_of::<AccessList>(), 16);
    assert_eq!(size_of::<AccessName>(), 16);
}

#[test]
fn null_callback_slot_is_a_null_pointer() {
    let none: OptCallbackThunk = None;
    // SAFETY: OptCallbackThunk and usize are both pointer-sized (pinned by
    // the const assertions); this reads the slot's raw representation.
    let raw: usize = unsafe { core::mem::transmute::<OptCallbackThunk, usize>(none) };
    assert_eq!(raw, 0, "a None callback slot must be a null pointer");
}

#[test]
fn some_callback_slot_is_the_fn_address() {
    // The thunk ABI is `C-unwind` (so a script panic can be caught host-side,
    // not abort the process); the `-unwind` variant is the same pointer size
    // as plain `C`, so the null-niche layout the boundary relies on is
    // unchanged - this test and the `size_of` pins above still hold.
    unsafe extern "C-unwind" fn noop(_: *mut c_void, _: *mut ScriptCtx) {}
    let f: CallbackThunk = noop;
    let some: OptCallbackThunk = Some(f);
    // SAFETY: pointer-sized transmute, as above.
    let raw: usize = unsafe { core::mem::transmute::<OptCallbackThunk, usize>(some) };
    assert_ne!(raw, 0);
    assert_eq!(raw, f as usize);
}

#[test]
fn clone_thunk_is_a_pointer_sized_fn() {
    // The clone thunk is an always-present slot (like construct/drop), not an
    // Option, so it is bit-for-bit the function address.
    unsafe extern "C" fn noop_clone(_: *const c_void, _: *mut c_void) {}
    let f: CloneThunk = noop_clone;
    assert_eq!(size_of::<CloneThunk>(), size_of::<usize>());
    // A fn pointer casts directly to its non-null code address.
    assert_ne!(f as usize, 0);
}

#[test]
fn deserialize_status_ok_is_zero() {
    assert_eq!(DeserializeStatus::OK, DeserializeStatus(0));
    assert!(DeserializeStatus::OK.is_ok());
    assert!(!DeserializeStatus(1).is_ok());
}

#[test]
fn empty_manifest_const_is_versioned_and_empty() {
    assert_eq!(ScriptManifest::EMPTY.abi_revision, SCRIPT_ABI_REVISION);
    assert_eq!(ScriptManifest::EMPTY.record_count, 0);
    assert!(ScriptManifest::EMPTY.records.is_null());
}

#[test]
fn empty_access_list_const_is_empty() {
    assert_eq!(AccessList::EMPTY.count, 0);
    assert!(AccessList::EMPTY.names.is_null());
}
