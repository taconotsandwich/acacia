//! Concrete 64-bit-host pins complementing the target-relative const
//! assertions in the parent module, plus the raw-representation facts the
//! boundary relies on (null callback niche, fn-pointer addresses).

use core::ffi::c_void;
use core::mem::{align_of, size_of};

use super::*;

#[test]
fn abi_revision_is_pinned() {
    assert_eq!(SCRIPT_ABI_REVISION, 0x1B4F_2D63);
}

#[test]
fn symbol_name_is_canonical_and_unversioned() {
    assert_eq!(SCRIPTS_MANIFEST_SYMBOL_STR, "_acacia_scripts");
    assert_eq!(SCRIPTS_MANIFEST_SYMBOL, b"_acacia_scripts\0");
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
fn field_kind_discriminants_are_pinned_and_dense() {
    // The discriminant is the number editor-facing manifests write, so it is
    // pinned variant by variant: dense from zero, in declaration order.
    let kinds = [
        FieldKind::Bool,
        FieldKind::I8,
        FieldKind::I16,
        FieldKind::I32,
        FieldKind::I64,
        FieldKind::U8,
        FieldKind::U16,
        FieldKind::U32,
        FieldKind::U64,
        FieldKind::F32,
        FieldKind::F64,
        FieldKind::Char,
        FieldKind::String,
        FieldKind::Vec2,
        FieldKind::Vec3,
        FieldKind::Vec4,
        FieldKind::Quat,
        FieldKind::NodeRef,
        FieldKind::AssetRef,
    ];
    for (expected, kind) in kinds.into_iter().enumerate() {
        assert_eq!(kind as u32, expected as u32);
    }
}

#[test]
fn manifest_size_and_align_pinned() {
    // The revision word plus two (count, pointer) sections - scripts and data
    // - which the 64-bit host packs into five pointer slots.
    assert_eq!(size_of::<ScriptManifest>(), 40);
    assert_eq!(align_of::<ScriptManifest>(), 8);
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
    unsafe extern "C" fn noop(_: *mut c_void, _: *mut ScriptCtx) -> CallbackStatus {
        CallbackStatus::OK
    }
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
    assert_eq!(ScriptManifest::EMPTY.data_record_count, 0);
    assert!(ScriptManifest::EMPTY.data_records.is_null());
}

#[test]
fn manifest_carries_its_data_records() {
    unsafe extern "C" fn noop_construct(_: *mut c_void) {}
    unsafe extern "C" fn noop_drop(_: *mut c_void) {}
    unsafe extern "C" fn noop_deserialize(
        _: *mut c_void,
        _: *const u8,
        _: usize,
    ) -> DeserializeStatus {
        DeserializeStatus::OK
    }

    const NAMES: [&str; 2] = ["demo::WeaponStats", "demo::LootTable"];
    // A plugin's data section is a `'static` array of records the manifest
    // points at. The layout numbers are arbitrary here; what crosses and is
    // read back is the name and the count.
    static RECORDS: [DataRecord; 2] = [
        DataRecord {
            name: NAMES[0],
            size: 8,
            align: 8,
            construct: noop_construct,
            drop_in_place: noop_drop,
            deserialize: noop_deserialize,
            fields: &[],
            field_defaults: &[],
        },
        DataRecord {
            name: NAMES[1],
            size: 24,
            align: 8,
            construct: noop_construct,
            drop_in_place: noop_drop,
            deserialize: noop_deserialize,
            fields: &[],
            field_defaults: &[],
        },
    ];

    let manifest = ScriptManifest {
        abi_revision: SCRIPT_ABI_REVISION,
        record_count: 0,
        records: core::ptr::null(),
        data_record_count: RECORDS.len(),
        data_records: RECORDS.as_ptr(),
    };

    assert_eq!(manifest.data_record_count, NAMES.len());
    for (index, expected) in NAMES.iter().enumerate() {
        // SAFETY: `data_records` points at RECORDS, a `'static` array of
        // exactly `data_record_count` elements.
        let record = unsafe { &*manifest.data_records.add(index) };
        assert_eq!(record.name, *expected);
    }
}

#[test]
fn an_undeclared_access_axis_is_an_empty_slice() {
    // Declaring nothing on an axis is the empty list, which the record holds
    // directly - there is no null span to distinguish from it.
    let empty: AccessList = &[];
    assert!(empty.is_empty());
}
