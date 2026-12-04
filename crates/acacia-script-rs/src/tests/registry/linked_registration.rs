//! Registration from the linked-in record slices, held against an explicit run
//! over the same records: both routes stage through the same core, so they must
//! land the same registry contents and fail the same way.

use core::ptr::fn_addr_eq;

use super::*;
use crate::registry::records::CallbackThunk;
use crate::registry::register_native_records;

#[cfg(feature = "plugin")]
#[test]
fn a_binary_without_script_builders_reports_no_linked_records() {
    assert!(!NativeScriptRegistry::has_linked_records());
    let mut registry = NativeScriptRegistry::new();
    registry.register_linked(None).unwrap();
    assert!(registry.is_empty());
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
        assert!(fn_addr_eq(entry.construct(), other.construct()), "{name} construct");
        assert!(
            fn_addr_eq(entry.register_column(), other.register_column()),
            "{name} column"
        );
        assert!(
            fn_addr_eq(entry.deserialize(), other.deserialize()),
            "{name} deserialize"
        );
        for cb in Callback::ALL {
            assert!(same_slot(entry.callback(cb), other.callback(cb)), "{name} {cb:?}");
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

#[test]
fn the_combined_entry_point_stages_exactly_as_the_script_path_does() {
    // Everything a script record can carry - callbacks, declared access, a
    // layout claim, authored fields and an execution order - so the entry
    // comparison has something to compare on the script side too.
    static FIELDS: [FieldMeta; 1] = [FieldMeta {
        replication: acacia_script_fields::ReplicationPolicy::NONE,
        name: "speed",
        asset_type: None,
        kind: FieldKind::F32,
        container: FieldContainer::Single,
        attributes: &[],
        former_names: &[],
        children: &[],
        variants: &[],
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
    register_native_records(&mut via_combined, &mut unused_data, &records, &[], None).expect("combined registration");

    let mut via_records = NativeScriptRegistry::new();
    via_records
        .register_records(&records, None)
        .expect("script registration");

    assert_eq!(via_records.len(), 2);
    assert!(unused_data.is_empty());
    assert_same_scripts(&via_combined, &via_records);
}

#[test]
fn a_foreign_claim_stops_a_record_run_before_it_stages() {
    let records = [mover_record("test_game::Mover")];
    let mut foreign = ForeignClaimTable::new();
    foreign.claim_csharp("test_game::Mover");

    let mut via_register = NativeScriptRegistry::new();
    let register_error = via_register.register_records(&records, Some(&foreign)).unwrap_err();

    let via_records = NativeScriptRegistry::new();
    // `unwrap_err` would want the staged table to be `Debug`, which an entry
    // full of raw thunks is not.
    let Err(records_error) = via_records.stage_records(&records, Some(&foreign)) else {
        panic!("the foreign claim should stop the record run");
    };

    assert!(matches!(records_error, RegistryError::ForeignCollision { .. }));
    assert_eq!(register_error, records_error);
    assert!(via_register.is_empty());
    assert!(via_records.is_empty());
}
