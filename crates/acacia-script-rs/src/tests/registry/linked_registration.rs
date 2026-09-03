//! Registration from the linked-in record slices, held against an explicit run
//! over the same records: both routes stage through the same core, so they must
//! land the same registry contents and fail the same way.

use core::ptr::fn_addr_eq;

use super::*;

use crate::__private::{DATA_RECORD_BUILDERS, SCRIPT_RECORD_BUILDERS};
use alloc::vec::Vec;

use crate::abi::{CallbackThunk, DataRecord, ScriptRecord};
use crate::registry::{register_linked_native, register_native_records};

/// This binary's own records, built from the same derive-emitted builders the
/// linked path calls, but handed over as plain slices.
fn built_records() -> (Vec<ScriptRecord>, Vec<DataRecord>) {
    (
        SCRIPT_RECORD_BUILDERS.iter().map(|build| build()).collect(),
        DATA_RECORD_BUILDERS.iter().map(|build| build()).collect(),
    )
}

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
fn the_linked_slices_register_exactly_what_an_explicit_record_run_registers() {
    let (script_records, data_records) = built_records();
    let mut run_scripts = NativeScriptRegistry::new();
    let mut run_data = NativeDataRegistry::new();
    register_native_records(
        &mut run_scripts,
        &mut run_data,
        &script_records,
        &data_records,
        None,
    )
    .expect("the explicit record run should register");

    let mut linked_scripts = NativeScriptRegistry::new();
    let mut linked_data = NativeDataRegistry::new();
    register_linked_native(&mut linked_scripts, &mut linked_data, None)
        .expect("the linked slices should register");

    // Not a vacuous comparison: this test binary declares one `#[data]` type
    // (and no `#[script]`, which the export tests pin), so both paths carry it.
    assert_eq!(linked_scripts.len(), SCRIPT_RECORD_BUILDERS.len());
    assert_eq!(linked_data.len(), DATA_RECORD_BUILDERS.len());
    assert!(!linked_data.is_empty());

    assert_same_scripts(&run_scripts, &linked_scripts);
    assert_same_data(&run_data, &linked_data);
}

#[test]
fn the_combined_entry_point_stages_exactly_as_the_script_path_does() {
    // Everything a script record can carry - callbacks, declared access, a
    // layout claim, authored fields and an execution order - so the entry
    // comparison has something to compare on the script side too.
    static FIELDS: [FieldMeta; 1] = [FieldMeta {
        name: "speed",
        asset_type: None,
        kind: FieldKind::F32,
        list: false,
    }];
    static CLAIMS: [LayoutClaim; 1] = [LayoutClaim {
        name: "test_game::Clock",
        axis: CLAIM_AXIS_RESOURCE_READ,
        size: 16,
        align: 8,
    }];
    let rich = ScriptRecord {
        callback_mask: CallbackMask::CB_UPDATE,
        update: Some(mover_update),
        execution_order: -7,
        fields: &FIELDS,
        ..claiming_record(&CLAIMS)
    };
    let records = [rich, bare_record("test_game::Second")];

    let mut via_combined = NativeScriptRegistry::new();
    let mut unused_data = NativeDataRegistry::new();
    register_native_records(&mut via_combined, &mut unused_data, &records, &[], None)
        .expect("combined registration");

    let mut via_records = NativeScriptRegistry::new();
    via_records
        .register_records(&records, None)
        .expect("script registration");

    assert_eq!(via_records.len(), 2);
    assert!(unused_data.is_empty());
    assert_same_scripts(&via_combined, &via_records);
}

#[test]
fn a_duplicate_is_the_same_error_through_both_paths() {
    let (_, data_records) = built_records();
    let mut via_records = NativeDataRegistry::new();
    via_records
        .register_records(&data_records)
        .expect("first registration");
    let records_error = via_records.register_records(&data_records).unwrap_err();

    let mut via_linked = NativeDataRegistry::new();
    via_linked.register_linked().expect("first registration");
    let linked_error = via_linked.register_linked().unwrap_err();

    assert!(matches!(
        linked_error,
        RegistryError::DuplicateDataType { .. }
    ));
    assert_eq!(records_error, linked_error);
    // The failed second attempt left the first registration standing.
    assert_eq!(via_linked.len(), via_records.len());
}

#[test]
fn a_foreign_claim_stops_a_record_run_before_it_stages() {
    let records = [mover_record("test_game::Mover")];
    let mut foreign = ForeignClaimTable::new();
    foreign.claim_csharp("test_game::Mover");

    let mut via_register = NativeScriptRegistry::new();
    let register_error = via_register
        .register_records(&records, Some(&foreign))
        .unwrap_err();

    let via_records = NativeScriptRegistry::new();
    // `unwrap_err` would want the staged table to be `Debug`, which an entry
    // full of raw thunks is not.
    let Err(records_error) = via_records.stage_records(&records, Some(&foreign)) else {
        panic!("the foreign claim should stop the record run");
    };

    assert!(matches!(
        records_error,
        RegistryError::ForeignCollision { .. }
    ));
    assert_eq!(register_error, records_error);
    assert!(via_register.is_empty());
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
    let mut scripts = NativeScriptRegistry::new();
    scripts
        .register_records(&records, None)
        .expect("script registration");

    let mut data = NativeDataRegistry::new();
    let error = register_linked_native(&mut scripts, &mut data, None).unwrap_err();

    assert!(matches!(error, RegistryError::CrossKindCollision { .. }));
    assert_eq!(scripts.len(), 1);
    assert!(data.is_empty());
}
