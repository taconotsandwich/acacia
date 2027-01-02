use acacia_core::engine::EntityBits;

#[test]
fn generalized_mutation_is_strictly_atomic_and_uses_utf16_patch_order() {
    assert_eq!(
        utf16_ordinal_cmp("\u{10000}", "\u{e000}"),
        CmpOrdering::Less
    );
    assert!(matches!(
        validate_mutation_patch_order(&[
            ReferenceMutationPatch::new("\u{e000}".to_owned(), vec![0], vec![0]),
            ReferenceMutationPatch::new("\u{10000}".to_owned(), vec![0], vec![0]),
        ]),
        Err(ReferenceTableError::MutationPatchesOutOfOrder { .. })
    ));

    let mut table = new_table();
    let current = ReferencePayload::new(0u64.to_le_bytes().to_vec(), BTreeMap::new());
    let before_revision = table.revision();
    let stale = vec![ReferenceMutationPatch::new(
        "Root".to_owned(),
        9u64.to_le_bytes().to_vec(),
        1u64.to_le_bytes().to_vec(),
    )];
    assert!(matches!(
        table.apply_mutation(
            ReferenceMutationSource::script(SCRIPT),
            Some(&current),
            &stale,
            &[detached_b(1)],
            None,
        ),
        Err(ReferenceTableError::MutationPatchStale { .. })
    ));
    assert!(table.is_empty());
    assert_eq!(table.revision(), before_revision);

    let other_owner = new_table().owner();
    let valid = vec![ReferenceMutationPatch::new(
        "Root".to_owned(),
        0u64.to_le_bytes().to_vec(),
        1u64.to_le_bytes().to_vec(),
    )];
    assert!(matches!(
        table.apply_mutation(
            ReferenceMutationSource::script(SCRIPT),
            Some(&current),
            &valid,
            &[detached_b(1)],
            Some(other_owner),
        ),
        Err(ReferenceTableError::CrossOwner { .. })
    ));
    assert!(table.is_empty());
}

#[test]
fn generalized_rollback_rejects_changed_or_substituted_patch_bytes() {
    let mut table = new_table();
    let current = ReferencePayload::new(0u64.to_le_bytes().to_vec(), BTreeMap::new());
    let patches = vec![ReferenceMutationPatch::new(
        "Root".to_owned(),
        0u64.to_le_bytes().to_vec(),
        1u64.to_le_bytes().to_vec(),
    )];
    let mutation = table
        .apply_mutation(
            ReferenceMutationSource::script(SCRIPT),
            Some(&current),
            &patches,
            &[detached_b(1)],
            None,
        )
        .unwrap();
    let mut changed = mutation.payload().clone();
    changed.fixed[0..8].copy_from_slice(&0u64.to_le_bytes());
    assert_eq!(
        table
            .rollback_mutation(
                ReferenceMutationSource::script(SCRIPT),
                Some(&changed),
                &patches,
                mutation.rollback(),
            )
            .unwrap_err(),
        ReferenceTableError::MutationPayloadChanged
    );
    let substituted = vec![ReferenceMutationPatch::new(
        "Root".to_owned(),
        0u64.to_le_bytes().to_vec(),
        (DETACHED_REFERENCE_EXTERNAL_FLAG | mutation.adopted()[0].id().value())
            .to_le_bytes()
            .to_vec(),
    )];
    assert!(matches!(
        table.rollback_mutation(
            ReferenceMutationSource::script(SCRIPT),
            Some(mutation.payload()),
            &substituted,
            mutation.rollback(),
        ),
        Err(ReferenceTableError::MissingExternalReference(_))
    ));
}

#[test]
fn derives_every_edge_from_payload_bytes_with_cycles_and_sharing() {
    let mut table = new_table();
    let mut transaction = table.transaction();
    let a = transaction.create(TYPE_A).unwrap();
    let b = transaction.create(TYPE_B).unwrap();
    transaction
        .replace_payload(
            a,
            payload_a(Targets {
                fixed: a.value(),
                scalar: b.value(),
                array: vec![b.value()],
                list: vec![b.value(), b.value()],
                set: vec![b.value()],
                lookup: vec![("only".to_owned(), b.value())],
                aggregates: vec![a.value(), b.value()],
            }),
        )
        .unwrap();
    transaction.commit().unwrap();

    let links = table.get(a).unwrap().links();
    assert_eq!(links.len(), 9);
    assert_eq!(links.iter().filter(|link| link.target() == a).count(), 2);
    assert!(links
        .iter()
        .any(|link| link.storage() == ReferenceEdgeStorage::Array));
    assert!(links
        .iter()
        .any(|link| link.storage() == ReferenceEdgeStorage::List));
    assert!(links
        .iter()
        .any(|link| link.storage() == ReferenceEdgeStorage::Set));
    assert!(links
        .iter()
        .any(|link| link.storage() == ReferenceEdgeStorage::DictionaryValue));
    assert!(links.iter().any(|link| matches!(
        link.slot(),
        ReferenceEdgeSlot::Dynamic {
            aggregate_path: Some(path),
            ..
        } if path == "Child"
    )));
}

#[test]
fn replacement_rederives_edges_and_rolls_back_contract_mismatch() {
    let mut table = new_table();
    let a = table.create(TYPE_A).unwrap();
    let b = table.create(TYPE_B).unwrap();
    assert!(matches!(
        table.replace_dynamic_field(a, "Array", collection(&[b.value()])),
        Err(ReferenceTableError::ReferenceMutationRequired { .. })
    ));
    let mut payload = table.get(a).unwrap().payload().clone();
    payload
        .dynamic
        .insert("Array".to_owned(), collection(&[b.value()]));
    table.replace_payload(a, payload).unwrap();
    assert!(table
        .get(a)
        .unwrap()
        .links()
        .iter()
        .any(|link| link.storage() == ReferenceEdgeStorage::Array && link.target() == b));

    let error = table
        .replace_payload(
            a,
            payload_a(Targets {
                lookup: vec![("wrong".to_owned(), a.value())],
                ..Targets::default()
            }),
        )
        .unwrap_err();
    assert!(matches!(
        error,
        ReferenceTableError::ContractMismatch { .. }
    ));
    assert!(table
        .get(a)
        .unwrap()
        .links()
        .iter()
        .any(|link| link.storage() == ReferenceEdgeStorage::Array && link.target() == b));
}

fn collection(values: &[u64]) -> Vec<u8> {
    let mut bytes = Vec::new();
    push_collection(&mut bytes, values);
    bytes
}

#[test]
fn missing_targets_are_hard_and_failed_insert_is_atomic() {
    let mut table = new_table();
    let error = table
        .insert(
            TYPE_A,
            payload_a(Targets {
                fixed: 99,
                ..Targets::default()
            }),
        )
        .unwrap_err();
    assert!(matches!(
        error,
        ReferenceTableError::MissingReferenceTarget { target, .. } if target.value() == 99
    ));
    assert!(table.is_empty());
    assert_eq!(table.create(TYPE_B).unwrap().value(), 1);
}

#[test]
fn transaction_loads_forward_cycle_and_advances_monotonically() {
    let mut table = new_table();
    let id_a = ReferenceId::new(42).unwrap();
    let id_b = ReferenceId::new(77).unwrap();
    let mut transaction = table.transaction();
    transaction
        .insert_loaded(
            id_a,
            TYPE_A,
            payload_a(Targets {
                fixed: id_b.value(),
                ..Targets::default()
            }),
        )
        .unwrap();
    transaction
        .insert_loaded(id_b, TYPE_B, payload_b(7))
        .unwrap();
    transaction.commit().unwrap();
    assert_eq!(table.create(TYPE_B).unwrap().value(), 78);
    assert!(matches!(
        table.remove(id_b),
        Err(ReferenceTableError::MissingReferenceTarget { .. })
    ));
    assert!(table.get(id_b).is_some());
}

#[test]
fn rejects_malformed_or_incomplete_payloads_and_high_bit_rids() {
    let mut table = new_table();
    let mut missing = payload_a(Targets::default());
    missing.dynamic.remove("List");
    assert!(matches!(
        table.insert(TYPE_A, missing),
        Err(ReferenceTableError::MissingDynamicField { .. })
    ));

    let mut unexpected = payload_a(Targets::default());
    unexpected.dynamic.insert("Forged".to_owned(), vec![0]);
    assert!(matches!(
        table.insert(TYPE_A, unexpected),
        Err(ReferenceTableError::UnexpectedDynamicField { .. })
    ));

    let mut truncated = payload_a(Targets::default());
    truncated
        .dynamic
        .insert("Array".to_owned(), 1i32.to_le_bytes().to_vec());
    assert!(matches!(
        table.insert(TYPE_A, truncated),
        Err(ReferenceTableError::InvalidDynamicPayload { .. })
    ));

    let high = payload_a(Targets {
        fixed: MAX_REFERENCE_ID + 1,
        ..Targets::default()
    });
    assert!(matches!(
        table.insert(TYPE_A, high),
        Err(ReferenceTableError::ReferenceIdOutOfRange(_))
    ));
}

#[test]
fn script_roots_validate_contracts_and_owner_identity() {
    let mut table = new_table();
    let a = table.create(TYPE_A).unwrap();
    let script_payload = ReferencePayload::new(a.value().to_le_bytes().to_vec(), BTreeMap::new());
    let roots = table
        .roots_from_script_payload(SCRIPT, &script_payload)
        .unwrap();
    assert_eq!(roots, vec![table.root(a).unwrap()]);
    assert!(table.mark(&roots).unwrap().is_reachable(a));
    assert_eq!(
        table
            .resolve_target(
                SerializedTypeOwnerKind::Script,
                SCRIPT,
                "Root",
                ReferenceFieldRole::Fixed,
                a,
            )
            .unwrap()
            .unwrap()
            .concrete_type_id(),
        TYPE_A
    );
    assert!(table
        .resolve_target(
            SerializedTypeOwnerKind::Script,
            SCRIPT,
            "Root",
            ReferenceFieldRole::Fixed,
            ReferenceId::NULL,
        )
        .unwrap()
        .is_none());
    assert!(matches!(
        table.resolve_target(
            SerializedTypeOwnerKind::Reference,
            TYPE_A,
            "Lookup",
            ReferenceFieldRole::Dynamic {
                role: DynamicReferenceRole::Value,
                aggregate_path: Some("Child".to_owned()),
            },
            a,
        ),
        Err(ReferenceTableError::ContractMismatch { .. })
    ));

    let mut other = new_table();
    let other_id = other.create(TYPE_B).unwrap();
    let other_root = other.root(other_id).unwrap();
    assert!(matches!(
        table.mark(&[other_root]),
        Err(ReferenceTableError::CrossOwner { .. })
    ));

    let missing_payload = ReferencePayload::new(99u64.to_le_bytes().to_vec(), BTreeMap::new());
    assert!(matches!(
        table.roots_from_script_payload(SCRIPT, &missing_payload),
        Err(ReferenceTableError::MissingReferenceTarget { .. })
    ));
}

#[test]
fn mark_sweep_handles_cycles_sharing_and_stale_marks() {
    let mut table = new_table();
    let mut transaction = table.transaction();
    let kept = transaction.create(TYPE_A).unwrap();
    let shared = transaction.create(TYPE_B).unwrap();
    let garbage = transaction.create(TYPE_A).unwrap();
    transaction
        .replace_payload(
            kept,
            payload_a(Targets {
                fixed: kept.value(),
                scalar: shared.value(),
                ..Targets::default()
            }),
        )
        .unwrap();
    transaction
        .replace_payload(
            garbage,
            payload_a(Targets {
                fixed: garbage.value(),
                ..Targets::default()
            }),
        )
        .unwrap();
    transaction
        .try_install_gc_handle(garbage, GCHandle(44))
        .unwrap();
    transaction.commit().unwrap();

    let root = table.root(kept).unwrap();
    let mark = table.mark(&[root]).unwrap();
    let collected = table.sweep(mark).unwrap();
    assert_eq!(collected.len(), 1);
    assert_eq!(collected[0].id(), garbage);
    assert_eq!(collected[0].entry().gc_handle(), GCHandle(44));
    assert!(table.get(kept).is_some());
    assert!(table.get(shared).is_some());

    let mark = table.mark(&[root]).unwrap();
    table.try_install_gc_handle(kept, GCHandle(9)).unwrap();
    let payload = table.get(kept).unwrap().payload().clone();
    table.replace_payload(kept, payload).unwrap();
    assert!(matches!(
        table.sweep(mark),
        Err(ReferenceTableError::StaleMark { .. })
    ));
}

#[test]
fn no_op_transaction_preserves_revision_but_handle_change_invalidates() {
    let mut table = new_table();
    let id = table.create(TYPE_B).unwrap();
    let root = table.root(id).unwrap();

    let mark = table.mark(&[root]).unwrap();
    let revision = table.revision();
    table.transaction().commit().unwrap();
    assert_eq!(table.revision(), revision);
    assert!(table.sweep(mark).unwrap().is_empty());

    let mark = table.mark(&[root]).unwrap();
    let revision = table.revision();
    let graph_revision = table.graph_revision();
    let mut transaction = table.transaction();
    transaction.try_install_gc_handle(id, GCHandle(71)).unwrap();
    transaction.commit().unwrap();
    assert_eq!(table.revision(), revision);
    assert!(table.graph_revision() > graph_revision);
    assert!(matches!(
        table.sweep(mark),
        Err(ReferenceTableError::StaleMark { .. })
    ));
}

#[test]
fn entry_revisions_advance_only_for_changed_payload_sections() {
    let mut table = new_table();
    let id = table.insert(TYPE_A, payload_a(Targets::default())).unwrap();
    let initial_table_revision = table.revision();
    let initial = table.get(id).unwrap();
    assert_eq!(initial.owner_revision(), 1);
    assert_eq!(initial.fixed_revision(), 1);
    assert_eq!(initial.dynamic_revision("Array"), Some(1));

    let same = initial.payload().clone();
    table.replace_payload(id, same).unwrap();
    assert_eq!(table.revision(), initial_table_revision);
    let unchanged = table.get(id).unwrap();
    assert_eq!(unchanged.owner_revision(), 1);
    assert_eq!(unchanged.fixed_revision(), 1);
    assert_eq!(unchanged.dynamic_revision("Array"), Some(1));

    let mut changed = unchanged.payload().clone();
    changed.dynamic.insert("Array".to_owned(), collection(&[0]));
    table.replace_payload(id, changed).unwrap();
    let changed = table.get(id).unwrap();
    assert_eq!(changed.owner_revision(), 2);
    assert_eq!(changed.fixed_revision(), 1);
    assert_eq!(changed.dynamic_revision("Array"), Some(2));
    assert_eq!(changed.dynamic_revision("List"), Some(1));
}

#[test]
fn script_packet_layout_signature_goldens() {
    let zero = field_blob(0x100, 0, Vec::new(), Vec::new(), Vec::new());
    let (zero_hash, zero_signature) = script_packet_layout_signature(&zero).unwrap();

    let dynamic = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_STRING,
        value_tag: DYNAMIC_TAG_AGGREGATE,
        name: "Lookup".to_owned(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: vec![
            AggregateLeaf {
                path: "Child".to_owned(),
                tag: FIELD_TAG_REFERENCE_RID,
                former_names: Vec::new(),
            },
            AggregateLeaf {
                path: "Value".to_owned(),
                tag: DYNAMIC_TAG_I32,
                former_names: Vec::new(),
            },
        ],
    };
    let rich = field_blob(
        0x200,
        8,
        vec![FieldEntry { former_names: Vec::new(),
            replication: Default::default(),
            type_tag: FIELD_TAG_REFERENCE_RID,
            ecs_offset: 0,
            name: "Root".to_owned(),
        }],
        vec![dynamic],
        vec![DynamicFieldDefault {
            name: "Lookup".to_owned(),
            bytes: (-1i32).to_le_bytes().to_vec(),
        }],
    );
    let (rich_hash, rich_signature) = script_packet_layout_signature(&rich).unwrap();

    assert_eq!(zero_hash, 0xf15d_bd02_c3ca_314a);
    assert_eq!(
        hex(&zero_signature),
        "1b0000006163616369612d7363726970742d7061636b65742d6c61796f75740000000000010000000000000000000000"
    );
    assert_eq!(rich_hash, 0xc087_beba_8c5b_5aa0);
    assert_eq!(
        hex(&rich_signature),
        "1b0000006163616369612d7363726970742d7061636b65742d6c61796f75740008000000080000000100000004000000526f6f7414000008000000000000000001000000060000004c6f6f6b757003001013000000000000000002000000050000004368696c64140500000056616c75650102050000004368696c64"
    );

    let mut excluded_metadata = rich.clone();
    excluded_metadata.dynamic_defaults[0].bytes = 0i32.to_le_bytes().to_vec();
    assert_eq!(
        script_packet_layout_signature(&excluded_metadata).unwrap(),
        (rich_hash, rich_signature)
    );
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn clone_keeps_rids_and_payloads_but_clears_runtime_ownership() {
    let mut table = new_table();
    let entity = Entity::new(3, 1);
    table.bind_entity(entity).unwrap();
    table.bind_entity(entity).unwrap();
    assert!(matches!(
        table.bind_entity(Entity::new(4, 1)),
        Err(ReferenceTableError::EntityAlreadyBound { .. })
    ));
    let id = table.create(TYPE_B).unwrap();
    assert_ne!(table.revision(), 0);
    assert_eq!(
        table.try_install_gc_handle(id, GCHandle(123)).unwrap(),
        GCHandle(123)
    );
    assert_eq!(
        table.try_install_gc_handle(id, GCHandle(456)).unwrap(),
        GCHandle(123)
    );
    assert!(matches!(
        table.try_install_gc_handle(id, GCHandle(0)),
        Err(ReferenceTableError::NullGCHandle)
    ));
    let mut clone = table.clone();
    assert_eq!(clone.entity(), None);
    assert_eq!(
        clone.get(id).unwrap().payload(),
        table.get(id).unwrap().payload()
    );
    assert_eq!(clone.get(id).unwrap().gc_handle(), GCHandle(0));
    assert_eq!(clone.create(TYPE_B).unwrap().value(), id.value() + 1);
    assert_ne!(clone.owner(), table.owner());
    assert_eq!(table.take_gc_handle(id).unwrap(), GCHandle(123));
    assert_eq!(table.take_gc_handle(id).unwrap(), GCHandle(0));
}

#[test]
fn transaction_replace_dynamic_field_and_resolve_target_among_multiple_fixed_rid_fields() {
    let mut metadata = fixture_metadata();
    metadata.reference_types[0].field_blob.dynamic_fields.push(DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_I32,
        key_tag: 0,
        value_tag: 0,
        name: "Tags".to_owned(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    });
    metadata.reference_types[0]
        .field_blob
        .dynamic_defaults
        .push(DynamicFieldDefault {
            name: "Tags".to_owned(),
            bytes: 0i32.to_le_bytes().to_vec(),
        });
    metadata.script_types[0].fields.push(FieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        type_tag: FIELD_TAG_REFERENCE_RID,
        ecs_offset: 8,
        name: "Second".to_owned(),
    });
    metadata.script_types[0].blob_size = 16;
    metadata.script_types[0].default_blob.resize(16, 0);
    metadata.reference_bindings.push(ReferenceBinding {
        owner_kind: SerializedTypeOwnerKind::Script,
        owner_type_id: SCRIPT,
        field_name: "Second".to_owned(),
        role: ReferenceFieldRole::Fixed,
        contract_id: ReferenceContractId(1),
    });

    let sealed = crate::field_map::reflection::seal_field_map_metadata_layout_fingerprints(metadata).unwrap();
    let schema = FieldMapResource::from_metadata(sealed).reference_schema();
    let mut table = ScriptReferenceTable::new(schema);

    let wrong_target = table.create(TYPE_A).unwrap();
    let right_target = table.create(TYPE_B).unwrap();
    assert_eq!(
        table
            .resolve_target(
                SerializedTypeOwnerKind::Script,
                SCRIPT,
                "Second",
                ReferenceFieldRole::Fixed,
                right_target,
            )
            .unwrap()
            .unwrap()
            .concrete_type_id(),
        TYPE_B
    );
    assert!(matches!(
        table.resolve_target(
            SerializedTypeOwnerKind::Script,
            SCRIPT,
            "Second",
            ReferenceFieldRole::Fixed,
            wrong_target,
        ),
        Err(ReferenceTableError::ContractMismatch { slot, .. })
            if *slot == ReferenceEdgeSlot::Fixed {
                field: "Second".to_owned(),
                offset: 8,
            }
    ));

    let base_payload = payload_a(Targets::default());
    let mut initial_dynamic = base_payload.dynamic().clone();
    initial_dynamic.insert("Tags".to_owned(), 0i32.to_le_bytes().to_vec());
    let initial_payload = ReferencePayload::new(base_payload.fixed().to_vec(), initial_dynamic);
    let source = table.insert(TYPE_A, initial_payload).unwrap();
    let mut updated_tags = 1i32.to_le_bytes().to_vec();
    updated_tags.extend_from_slice(&42i32.to_le_bytes());

    let mut tx = table.transaction();
    assert!(matches!(
        tx.replace_dynamic_field(source, "Scalar", 0u64.to_le_bytes().to_vec()),
        Err(ReferenceTableError::ReferenceMutationRequired { ref field_name }) if field_name == "Scalar"
    ));
    tx.replace_dynamic_field(source, "Tags", updated_tags.clone()).unwrap();
    tx.commit().unwrap();
    assert_eq!(table.get(source).unwrap().dynamic().get("Tags"), Some(&updated_tags));
}

#[test]
fn drain_gc_handles_clears_installed_handles_and_bumps_graph_revision() {
    let mut table = new_table();
    let with_handle = table.create(TYPE_B).unwrap();
    let without_handle = table.create(TYPE_B).unwrap();
    table.try_install_gc_handle(with_handle, GCHandle(909)).unwrap();
    let layout_id = table.get(with_handle).unwrap().layout_id();
    let before_revision = table.graph_revision();

    let drained = table.drain_gc_handles().unwrap();
    assert_eq!(drained.len(), 1);
    assert_eq!(drained[0].id(), with_handle);
    assert_eq!(drained[0].concrete_type_id(), TYPE_B);
    assert_eq!(drained[0].layout_id(), layout_id);
    assert_eq!(drained[0].gc_handle(), GCHandle(909));
    assert_eq!(table.get(with_handle).unwrap().gc_handle(), GCHandle(0));
    assert_eq!(table.get(without_handle).unwrap().gc_handle(), GCHandle(0));
    assert!(table.graph_revision() > before_revision);

    let after_revision = table.graph_revision();
    assert!(table.drain_gc_handles().unwrap().is_empty());
    assert_eq!(table.graph_revision(), after_revision);
}
