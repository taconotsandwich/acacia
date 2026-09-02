//! Registration from the linked-in record slices, held against the manifest
//! walk it makes unnecessary: the same records, staged through the same core,
//! must land the same registry contents and fail the same way.

use core::ptr::fn_addr_eq;

use super::*;

use crate::__private::{scripts_manifest, DATA_RECORD_BUILDERS, SCRIPT_RECORD_BUILDERS};
use crate::abi::CallbackThunk;
use crate::registry::linked::ScriptRecords;
use crate::registry::register_linked_native;

/// Whether two callback slots hold the same thunk. Function pointers carry no
/// unique identity, so the two are compared by address, and an absent slot
/// matches an absent one only.
fn same_slot(left: Option<CallbackThunk>, right: Option<CallbackThunk>) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(left), Some(right)) => fn_addr_eq(left, right),
        _ => false,
    }
}

/// Assert two script registries hold the same type table: the same ids, and per
/// id the same name, mask, order, layout, thunks, declared access, authored
/// fields and layout claims.
fn assert_same_scripts(left: &NativeScriptRegistry, right: &NativeScriptRegistry) {
    assert_eq!(left.len(), right.len(), "same number of script types");
    for entry in left.iter() {
        let name = entry.name().as_str();
        let other = right
            .get(entry.type_id())
            .unwrap_or_else(|| panic!("{name} is missing from the other registry"));
        assert_eq!(name, other.name().as_str());
        assert_eq!(entry.callback_mask().0, other.callback_mask().0, "{name}");
        assert_eq!(entry.execution_order(), other.execution_order(), "{name}");
        assert_eq!(entry.size(), other.size(), "{name}");
        assert_eq!(entry.align(), other.align(), "{name}");
        assert!(
            fn_addr_eq(entry.construct(), other.construct()),
            "{name} construct"
        );
        assert!(
            fn_addr_eq(entry.drop_in_place(), other.drop_in_place()),
            "{name} drop"
        );
        assert!(
            fn_addr_eq(entry.clone_thunk(), other.clone_thunk()),
            "{name} clone"
        );
        assert!(
            fn_addr_eq(entry.deserialize(), other.deserialize()),
            "{name} deserialize"
        );
        for cb in Callback::ALL {
            assert!(
                same_slot(entry.callback(cb), other.callback(cb)),
                "{name} {cb:?}"
            );
        }
        assert_eq!(entry.component_reads(), other.component_reads(), "{name}");
        assert_eq!(entry.component_writes(), other.component_writes(), "{name}");
        assert_eq!(entry.resource_reads(), other.resource_reads(), "{name}");
        assert_eq!(entry.resource_writes(), other.resource_writes(), "{name}");
        assert_eq!(entry.event_reads(), other.event_reads(), "{name}");
        assert_eq!(entry.fields(), other.fields(), "{name}");
        assert_eq!(entry.layout_claims(), other.layout_claims(), "{name}");
    }
}

/// The data twin of [`assert_same_scripts`].
fn assert_same_data(left: &NativeDataRegistry, right: &NativeDataRegistry) {
    assert_eq!(left.len(), right.len(), "same number of data types");
    for entry in left.iter() {
        let name = entry.name().as_str();
        let other = right
            .get(entry.type_id())
            .unwrap_or_else(|| panic!("{name} is missing from the other registry"));
        assert_eq!(name, other.name().as_str());
        assert_eq!(entry.catalog_id(), other.catalog_id(), "{name}");
        assert_eq!(entry.size(), other.size(), "{name}");
        assert_eq!(entry.align(), other.align(), "{name}");
        assert!(
            fn_addr_eq(entry.construct(), other.construct()),
            "{name} construct"
        );
        assert!(
            fn_addr_eq(entry.drop_in_place(), other.drop_in_place()),
            "{name} drop"
        );
        assert!(
            fn_addr_eq(entry.deserialize(), other.deserialize()),
            "{name} deserialize"
        );
        assert_eq!(entry.fields(), other.fields(), "{name}");
    }
}

#[test]
fn the_linked_slices_register_exactly_what_the_manifest_walk_registers() {
    let mut manifest_scripts = NativeScriptRegistry::new();
    let mut manifest_data = NativeDataRegistry::new();
    // SAFETY: `scripts_manifest` publishes this binary's own `'static` manifest,
    // built by the same derive-emitted builders the linked path calls.
    unsafe {
        register_native_manifest(
            &mut manifest_scripts,
            &mut manifest_data,
            &*scripts_manifest(),
            None,
        )
    }
    .expect("the manifest walk should register");

    let mut linked_scripts = NativeScriptRegistry::new();
    let mut linked_data = NativeDataRegistry::new();
    register_linked_native(&mut linked_scripts, &mut linked_data, None)
        .expect("the linked slices should register");

    // Not a vacuous comparison: this test binary declares one `#[data]` type
    // (and no `#[script]`, which the export tests pin), so both paths carry it.
    assert_eq!(linked_scripts.len(), SCRIPT_RECORD_BUILDERS.len());
    assert_eq!(linked_data.len(), DATA_RECORD_BUILDERS.len());
    assert!(!linked_data.is_empty());

    assert_same_scripts(&manifest_scripts, &linked_scripts);
    assert_same_data(&manifest_data, &linked_data);
}

#[test]
fn a_record_run_stages_exactly_as_the_manifest_section_does() {
    // Everything a script record can carry - callbacks, declared access, a
    // layout claim, authored fields and an execution order - so the entry
    // comparison has something to compare on the script side too.
    static FIELDS: [FieldMeta; 1] = [FieldMeta {
        name_ptr: b"speed".as_ptr(),
        name_len: 5,
        asset_type_ptr: core::ptr::null(),
        asset_type_len: 0,
        kind: FieldKind::F32 as u32,
        flags: 0,
    }];
    static CLAIMS: [LayoutClaim; 1] = [LayoutClaim {
        name: AccessName {
            ptr: b"test_game::Clock".as_ptr(),
            len: 16,
        },
        axis: CLAIM_AXIS_RESOURCE_READ,
        size: 16,
        align: 8,
    }];
    let rich = ScriptRecord {
        callback_mask: CallbackMask::CB_UPDATE,
        update: Some(mover_update),
        execution_order: -7,
        fields: FIELDS.as_ptr(),
        field_count: FIELDS.len(),
        ..claiming_record(&CLAIMS)
    };
    let records = [rich, bare_record("test_game::Second")];

    let m = manifest(&records);
    let mut via_manifest = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call; every span outlives it.
    unsafe { via_manifest.register_manifest(&m, None) }.expect("manifest registration");

    let mut via_records = NativeScriptRegistry::new();
    let staged = via_records
        .stage_records(ScriptRecords(&records), None)
        .expect("record-run staging");
    via_records.by_id.extend(staged);

    assert_eq!(via_records.len(), 2);
    assert_same_scripts(&via_manifest, &via_records);
}

#[test]
fn a_duplicate_is_the_same_error_through_both_paths() {
    let mut via_manifest = NativeDataRegistry::new();
    // SAFETY: `scripts_manifest` publishes this binary's own `'static` manifest.
    unsafe { via_manifest.register_manifest(&*scripts_manifest()) }.expect("first registration");
    // SAFETY: as above; the second walk reads the same manifest.
    let manifest_error =
        unsafe { via_manifest.register_manifest(&*scripts_manifest()) }.unwrap_err();

    let mut via_linked = NativeDataRegistry::new();
    via_linked.register_linked().expect("first registration");
    let linked_error = via_linked.register_linked().unwrap_err();

    assert!(matches!(
        linked_error,
        RegistryError::DuplicateDataType { .. }
    ));
    assert_eq!(manifest_error, linked_error);
    // The failed second attempt left the first registration standing.
    assert_eq!(via_linked.len(), via_manifest.len());
}

#[test]
fn a_foreign_claim_stops_a_record_run_as_it_stops_a_manifest() {
    let records = [mover_record("test_game::Mover")];
    let m = manifest(&records);
    let mut foreign = ForeignClaimTable::new();
    foreign.claim_csharp("test_game::Mover");

    let mut via_manifest = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    let manifest_error = unsafe { via_manifest.register_manifest(&m, Some(&foreign)) }.unwrap_err();

    let via_records = NativeScriptRegistry::new();
    // `unwrap_err` would want the staged table to be `Debug`, which an entry
    // full of raw thunks is not.
    let Err(records_error) = via_records.stage_records(ScriptRecords(&records), Some(&foreign))
    else {
        panic!("the foreign claim should stop the record run");
    };

    assert!(matches!(
        records_error,
        RegistryError::ForeignCollision { .. }
    ));
    assert_eq!(manifest_error, records_error);
    assert!(via_manifest.is_empty());
    assert!(via_records.is_empty());
}

#[test]
fn a_cross_kind_collision_leaves_both_registries_untouched() {
    // The linked data type's own id, claimed by a script first: the combined
    // entry point must reject the batch before either table changes.
    let mut probe = NativeDataRegistry::new();
    probe.register_linked().expect("linked data registration");
    let claimed = probe.iter().next().expect("one linked data type").name();
    assert_eq!(
        claimed.as_str(),
        "acacia_script_rs::OnlyData",
        "the export tests own this binary's only `#[data]` type"
    );

    let records = [bare_record("acacia_script_rs::OnlyData")];
    let m = manifest(&records);
    let mut scripts = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    unsafe { scripts.register_manifest(&m, None) }.expect("script registration");

    let mut data = NativeDataRegistry::new();
    let error = register_linked_native(&mut scripts, &mut data, None).unwrap_err();

    assert!(matches!(error, RegistryError::CrossKindCollision { .. }));
    assert_eq!(scripts.len(), 1);
    assert!(data.is_empty());
}
