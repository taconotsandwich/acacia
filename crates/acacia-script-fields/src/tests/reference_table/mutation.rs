
fn push_collection(out: &mut Vec<u8>, values: &[u64]) {
    out.extend_from_slice(&(values.len() as i32).to_le_bytes());
    for value in values {
        out.extend_from_slice(&value.to_le_bytes());
    }
}

fn payload_a(targets: Targets) -> ReferencePayload {
    let mut dynamic = BTreeMap::new();
    dynamic.insert("Scalar".to_owned(), targets.scalar.to_le_bytes().to_vec());
    for (name, values) in [
        ("Array", targets.array),
        ("List", targets.list),
        ("Set", targets.set),
    ] {
        let mut bytes = Vec::new();
        push_collection(&mut bytes, &values);
        dynamic.insert(name.to_owned(), bytes);
    }
    let mut lookup = Vec::new();
    lookup.extend_from_slice(&(targets.lookup.len() as i32).to_le_bytes());
    for (key, target) in targets.lookup {
        lookup.extend_from_slice(&(key.len() as i32).to_le_bytes());
        lookup.extend_from_slice(key.as_bytes());
        lookup.extend_from_slice(&8i32.to_le_bytes());
        lookup.extend_from_slice(&target.to_le_bytes());
    }
    dynamic.insert("Lookup".to_owned(), lookup);
    let mut aggregates = Vec::new();
    aggregates.extend_from_slice(&(targets.aggregates.len() as i32).to_le_bytes());
    for target in targets.aggregates {
        aggregates.extend_from_slice(&8i32.to_le_bytes());
        aggregates.extend_from_slice(&target.to_le_bytes());
    }
    dynamic.insert("Aggregates".to_owned(), aggregates);
    ReferencePayload::new(targets.fixed.to_le_bytes().to_vec(), dynamic)
}

fn payload_b(value: i32) -> ReferencePayload {
    ReferencePayload::new(value.to_le_bytes().to_vec(), BTreeMap::new())
}

fn detached_a(targets: Targets) -> DetachedReferenceNode {
    DetachedReferenceNode::new(TYPE_A, payload_a(targets))
}

fn detached_b(value: i32) -> DetachedReferenceNode {
    DetachedReferenceNode::new(TYPE_B, payload_b(value))
}

#[test]
fn owner_payload_remap_nulls_direct_and_aggregate_roles_and_collapses_sets() {
    let payload = payload_a(Targets {
        fixed: 2,
        scalar: 3,
        array: vec![2, 4],
        list: vec![3],
        set: vec![2, 3],
        lookup: vec![("Key".to_owned(), 2)],
        aggregates: vec![3],
    });
    let remapped = schema()
        .remap_owner_payload_references(
            SerializedTypeOwnerKind::Reference,
            TYPE_A,
            &payload,
            |target| {
                Ok(if matches!(target.value(), 2 | 3) {
                    ReferenceId::NULL
                } else {
                    target
                })
            },
        )
        .unwrap();
    assert_eq!(
        remapped,
        payload_a(Targets {
            fixed: 0,
            scalar: 0,
            array: vec![0, 4],
            list: vec![0],
            set: vec![0],
            lookup: vec![("Key".to_owned(), 0)],
            aggregates: vec![0],
        })
    );
}

#[test]
fn owner_payload_role_surface_reads_and_rewrites_exact_dynamic_aggregate_slot() {
    let payload = payload_a(Targets {
        fixed: 1,
        scalar: 2,
        array: vec![3, 4],
        list: vec![5],
        set: vec![6, 7],
        lookup: vec![("Key".to_owned(), 8)],
        aggregates: vec![9, 10],
    });
    let schema = schema();
    let roles = schema
        .owner_payload_reference_roles(SerializedTypeOwnerKind::Reference, TYPE_A, &payload)
        .unwrap();
    let aggregate = roles
        .iter()
        .find(|role| {
            role.slot()
                == &ReferenceEdgeSlot::Dynamic {
                    field: "Aggregates".to_owned(),
                    index: Some(1),
                    aggregate_path: Some("Child".to_owned()),
                }
        })
        .unwrap();
    assert_eq!(aggregate.target(), ReferenceId::new(10).unwrap());
    assert_eq!(aggregate.storage(), ReferenceEdgeStorage::Array);
    assert!(aggregate.contract().accepts(TYPE_A));
    assert!(aggregate.contract().accepts(TYPE_B));

    let replaced = schema
        .replace_owner_payload_reference(
            SerializedTypeOwnerKind::Reference,
            TYPE_A,
            &payload,
            aggregate.slot(),
            ReferenceRoleReplacement::Reference {
                id: ReferenceId::new(42).unwrap(),
                concrete_type_id: TYPE_B,
            },
        )
        .unwrap();
    assert_eq!(
        replaced,
        payload_a(Targets {
            fixed: 1,
            scalar: 2,
            array: vec![3, 4],
            list: vec![5],
            set: vec![6, 7],
            lookup: vec![("Key".to_owned(), 8)],
            aggregates: vec![9, 42],
        })
    );
}

#[test]
fn owner_payload_role_surface_validates_contract_and_canonicalizes_sets() {
    let payload = payload_a(Targets {
        set: vec![2, 3],
        lookup: vec![("Key".to_owned(), 4)],
        ..Targets::default()
    });
    let schema = schema();
    let roles = schema
        .owner_payload_reference_roles(SerializedTypeOwnerKind::Reference, TYPE_A, &payload)
        .unwrap();
    let lookup = roles
        .iter()
        .find(|role| {
            role.slot()
                == &ReferenceEdgeSlot::Dynamic {
                    field: "Lookup".to_owned(),
                    index: Some(0),
                    aggregate_path: Some("Child".to_owned()),
                }
        })
        .unwrap();
    let mismatch = schema
        .replace_owner_payload_reference(
            SerializedTypeOwnerKind::Reference,
            TYPE_A,
            &payload,
            lookup.slot(),
            ReferenceRoleReplacement::Reference {
                id: ReferenceId::new(9).unwrap(),
                concrete_type_id: TYPE_A,
            },
        )
        .unwrap_err();
    assert!(matches!(
        mismatch,
        ReferenceTableError::ContractMismatch { .. }
    ));

    let set = roles
        .iter()
        .find(|role| {
            role.slot()
                == &ReferenceEdgeSlot::Dynamic {
                    field: "Set".to_owned(),
                    index: Some(0),
                    aggregate_path: None,
                }
        })
        .unwrap();
    let replaced = schema
        .replace_owner_payload_reference(
            SerializedTypeOwnerKind::Reference,
            TYPE_A,
            &payload,
            set.slot(),
            ReferenceRoleReplacement::Reference {
                id: ReferenceId::new(3).unwrap(),
                concrete_type_id: TYPE_A,
            },
        )
        .unwrap();
    assert_eq!(
        replaced.dynamic()["Set"],
        [1i32.to_le_bytes().as_slice(), 3u64.to_le_bytes().as_slice()].concat()
    );
}

#[test]
fn adopts_local_cycles_and_sharing_with_stable_local_mapping() {
    let mut table = new_table();
    let nodes = vec![
        detached_a(Targets {
            fixed: 1,
            scalar: 2,
            array: vec![2, 2],
            aggregates: vec![1, 2],
            ..Targets::default()
        }),
        detached_b(17),
    ];

    let adopted = table.adopt_graph(&nodes, None).unwrap();
    assert_eq!(adopted.len(), 2);
    assert_eq!(adopted[0].local_id(), 1);
    assert_eq!(adopted[0].id().value(), 1);
    assert_eq!(adopted[1].local_id(), 2);
    assert_eq!(adopted[1].id().value(), 2);
    let links = table.get(adopted[0].id()).unwrap().links();
    assert_eq!(
        links
            .iter()
            .filter(|link| link.target() == adopted[0].id())
            .count(),
        2
    );
    assert_eq!(
        links
            .iter()
            .filter(|link| link.target() == adopted[1].id())
            .count(),
        4
    );
    table.validate_graph().unwrap();
}

#[test]
fn adoption_accepts_only_exact_preexisting_external_owner_and_id() {
    let mut table = new_table();
    let external = table.create(TYPE_B).unwrap();
    let encoded = DETACHED_REFERENCE_EXTERNAL_FLAG | external.value();
    let adopted = table
        .adopt_graph(
            &[detached_a(Targets {
                fixed: encoded,
                ..Targets::default()
            })],
            Some(table.owner()),
        )
        .unwrap();
    assert_eq!(
        table.get(adopted[0].id()).unwrap().links()[0].target(),
        external
    );

    let other_owner = new_table().owner();
    let before_len = table.len();
    let before_revision = table.revision();
    assert!(matches!(
        table.adopt_graph(
            &[detached_a(Targets {
                fixed: encoded,
                ..Targets::default()
            })],
            Some(other_owner),
        ),
        Err(ReferenceTableError::CrossOwner { .. })
    ));
    assert_eq!(table.len(), before_len);
    assert_eq!(table.revision(), before_revision);

    let missing = DETACHED_REFERENCE_EXTERNAL_FLAG | 77;
    assert!(matches!(
        table.adopt_graph(
            &[detached_a(Targets {
                fixed: missing,
                ..Targets::default()
            })],
            Some(table.owner()),
        ),
        Err(ReferenceTableError::MissingExternalReference(id)) if id.value() == 77
    ));
    assert_eq!(table.len(), before_len);
}

#[test]
fn failed_adoption_rolls_back_allocations_and_payload_remapping() {
    let mut table = new_table();
    let error = table
        .adopt_graph(
            &[detached_a(Targets {
                fixed: 2,
                ..Targets::default()
            })],
            None,
        )
        .unwrap_err();
    assert!(matches!(
        error,
        ReferenceTableError::DetachedReferenceOutOfRange {
            local_id: 2,
            node_count: 1
        }
    ));
    assert!(table.is_empty());
    assert_eq!(table.create(TYPE_B).unwrap().value(), 1);

    let before_revision = table.revision();
    let contract_error = table
        .adopt_graph(
            &[
                detached_a(Targets {
                    lookup: vec![("bad".to_owned(), 1)],
                    ..Targets::default()
                }),
                detached_b(2),
            ],
            None,
        )
        .unwrap_err();
    assert!(matches!(
        contract_error,
        ReferenceTableError::ContractMismatch { .. }
    ));
    assert_eq!(table.len(), 1);
    assert_eq!(table.revision(), before_revision);
}

#[test]
fn generalized_script_mutation_adopts_and_rolls_back_exact_payload_and_handle() {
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
            &[detached_b(7)],
            None,
        )
        .unwrap();
    let adopted = mutation.adopted()[0];
    assert_eq!(
        u64::from_le_bytes(mutation.payload().fixed().try_into().unwrap()),
        adopted.id().value()
    );
    assert_eq!(mutation.rollback().revision(), table.revision());
    table
        .try_install_gc_handle(adopted.id(), GCHandle(0xfeed))
        .unwrap();

    let (restored, collected) = table
        .rollback_mutation(
            ReferenceMutationSource::script(SCRIPT),
            Some(mutation.payload()),
            &patches,
            mutation.rollback(),
        )
        .unwrap();
    assert_eq!(restored, current);
    assert_eq!(collected.len(), 1);
    assert_eq!(collected[0].entry().gc_handle(), GCHandle(0xfeed));
    assert!(table.is_empty());
    assert!(table.create(TYPE_B).unwrap().value() > adopted.id().value());
}

#[test]
fn generalized_zero_node_reference_mutation_still_revises_and_rolls_back() {
    let mut table = new_table();
    let source = table.insert(TYPE_B, payload_b(3)).unwrap();
    let before_revision = table.revision();
    let patches = vec![ReferenceMutationPatch::new(
        "Value".to_owned(),
        3i32.to_le_bytes().to_vec(),
        9i32.to_le_bytes().to_vec(),
    )];
    let mutation = table
        .apply_mutation(
            ReferenceMutationSource::reference(TYPE_B, source),
            None,
            &patches,
            &[],
            None,
        )
        .unwrap();
    assert!(table.revision() > before_revision);
    assert!(mutation.adopted().is_empty());
    assert_eq!(table.get(source).unwrap().fixed(), &9i32.to_le_bytes());

    let (restored, collected) = table
        .rollback_mutation(
            ReferenceMutationSource::reference(TYPE_B, source),
            None,
            &patches,
            mutation.rollback(),
        )
        .unwrap();
    assert!(collected.is_empty());
    assert_eq!(restored.fixed(), &3i32.to_le_bytes());
    assert_eq!(table.get(source).unwrap().fixed(), &3i32.to_le_bytes());
}

#[test]
fn generalized_mutation_remaps_every_dynamic_reference_shape() {
    let mut table = new_table();
    let source = table.insert(TYPE_A, payload_a(Targets::default())).unwrap();
    let empty_collection = 0i32.to_le_bytes().to_vec();
    let direct_local = 1u64.to_le_bytes().to_vec();
    let mut collection_local = 1i32.to_le_bytes().to_vec();
    collection_local.extend_from_slice(&1u64.to_le_bytes());
    let mut aggregate_local = 1i32.to_le_bytes().to_vec();
    aggregate_local.extend_from_slice(&8i32.to_le_bytes());
    aggregate_local.extend_from_slice(&1u64.to_le_bytes());
    let mut lookup_local = 1i32.to_le_bytes().to_vec();
    lookup_local.extend_from_slice(&1i32.to_le_bytes());
    lookup_local.extend_from_slice(b"k");
    lookup_local.extend_from_slice(&8i32.to_le_bytes());
    lookup_local.extend_from_slice(&1u64.to_le_bytes());
    let patches = vec![
        ReferenceMutationPatch::new(
            "Aggregates".to_owned(),
            empty_collection.clone(),
            aggregate_local,
        ),
        ReferenceMutationPatch::new(
            "Array".to_owned(),
            empty_collection.clone(),
            collection_local.clone(),
        ),
        ReferenceMutationPatch::new(
            "List".to_owned(),
            empty_collection.clone(),
            collection_local.clone(),
        ),
        ReferenceMutationPatch::new(
            "Lookup".to_owned(),
            empty_collection.clone(),
            lookup_local,
        ),
        ReferenceMutationPatch::new(
            "Next".to_owned(),
            0u64.to_le_bytes().to_vec(),
            direct_local.clone(),
        ),
        ReferenceMutationPatch::new(
            "Scalar".to_owned(),
            0u64.to_le_bytes().to_vec(),
            direct_local,
        ),
        ReferenceMutationPatch::new("Set".to_owned(), empty_collection, collection_local),
    ];
    let mutation = table
        .apply_mutation(
            ReferenceMutationSource::reference(TYPE_A, source),
            None,
            &patches,
            &[detached_b(11)],
            None,
        )
        .unwrap();
    let target = mutation.adopted()[0].id();
    let entry = table.get(source).unwrap();
    assert_eq!(entry.links().len(), 7);
    assert!(entry.links().iter().all(|link| link.target() == target));

    table
        .rollback_mutation(
            ReferenceMutationSource::reference(TYPE_A, source),
            None,
            &patches,
            mutation.rollback(),
        )
        .unwrap();
    assert!(table
        .get(source)
        .unwrap()
        .links()
        .iter()
        .all(|link| link.target().is_null()));
}

#[test]
fn generalized_mutation_canonicalizes_set_after_local_and_external_remap() {
    let mut table = new_table();
    let external = table.create(TYPE_B).unwrap();
    let source = table.create(TYPE_A).unwrap();
    let mut replacement = 3i32.to_le_bytes().to_vec();
    replacement.extend_from_slice(&1u64.to_le_bytes());
    replacement.extend_from_slice(&1u64.to_le_bytes());
    replacement
        .extend_from_slice(&(DETACHED_REFERENCE_EXTERNAL_FLAG | external.value()).to_le_bytes());
    let patches = vec![ReferenceMutationPatch::new(
        "Set".to_owned(),
        0i32.to_le_bytes().to_vec(),
        replacement,
    )];
    let owner = table.owner();
    let mutation = table
        .apply_mutation(
            ReferenceMutationSource::reference(TYPE_A, source),
            None,
            &patches,
            &[detached_b(3)],
            Some(owner),
        )
        .unwrap();
    let local = mutation.adopted()[0].id();
    let bytes = table.get(source).unwrap().dynamic().get("Set").unwrap();
    assert_eq!(&bytes[0..4], &2i32.to_le_bytes());
    assert_eq!(
        u64::from_le_bytes(bytes[4..12].try_into().unwrap()),
        external.value()
    );
    assert_eq!(
        u64::from_le_bytes(bytes[12..20].try_into().unwrap()),
        local.value()
    );
}

#[test]
fn entry_dynamic_reference_indexes_track_exact_offsets_and_zero_node_rollback_guards() {
    use super::mutation::AdoptedReference;
    use super::types::ReferenceOwnerId;

    let mut table = new_table();
    let target = table.create(TYPE_B).unwrap();
    let source = table
        .insert(
            TYPE_A,
            payload_a(Targets {
                scalar: target.value(),
                list: vec![target.value()],
                ..Targets::default()
            }),
        )
        .unwrap();

    let entry = table.get(source).unwrap();
    assert_eq!(entry.dynamic_reference_index(""), None);
    assert_eq!(entry.dynamic_reference_index("xyzzy"), None);
    let scalar_index = entry.dynamic_reference_index("Scalar").unwrap();
    assert_eq!(scalar_index.len(), 1);
    assert_eq!(scalar_index[0].byte_offset(), 0);
    assert_eq!(scalar_index[0].target(), target);
    assert_eq!(scalar_index[0].storage(), ReferenceEdgeStorage::Direct);
    let list_index = entry.dynamic_reference_index("List").unwrap();
    assert_eq!(list_index.len(), 1);
    assert_eq!(list_index[0].byte_offset(), 4);
    assert_eq!(list_index[0].target(), target);
    assert_eq!(list_index[0].storage(), ReferenceEdgeStorage::List);

    let owner = table.owner();
    let initial_b = table.insert(TYPE_B, payload_b(5)).unwrap();
    let zero_patches = vec![ReferenceMutationPatch::new(
        "Value".to_owned(),
        5i32.to_le_bytes().to_vec(),
        7i32.to_le_bytes().to_vec(),
    )];
    let wrong_owner = ReferenceOwnerId(owner.0 + 1);
    assert!(matches!(
        table.apply_mutation(
            ReferenceMutationSource::reference(TYPE_B, initial_b),
            None,
            &zero_patches,
            &[],
            Some(wrong_owner),
        ),
        Err(ReferenceTableError::CrossOwner { expected, actual })
            if expected == owner && actual == wrong_owner
    ));
    let same_owner_mutation = table
        .apply_mutation(
            ReferenceMutationSource::reference(TYPE_B, initial_b),
            None,
            &zero_patches,
            &[],
            Some(owner),
        )
        .unwrap();
    table
        .rollback_mutation(
            ReferenceMutationSource::reference(TYPE_B, initial_b),
            None,
            &zero_patches,
            same_owner_mutation.rollback(),
        )
        .unwrap();

    let node_patches = vec![ReferenceMutationPatch::new(
        "Next".to_owned(),
        0u64.to_le_bytes().to_vec(),
        1u64.to_le_bytes().to_vec(),
    )];
    let mutation = table
        .apply_mutation(
            ReferenceMutationSource::reference(TYPE_A, source),
            None,
            &node_patches,
            &[detached_b(13)],
            None,
        )
        .unwrap();
    let adopted = mutation.adopted()[0];
    let rollback = mutation.rollback();
    let wrong_layout_rollback = super::mutation::ReferenceMutationRollback::new(
        rollback.owner(),
        rollback.revision(),
        rollback.source(),
        rollback.pre_payload_fingerprint(),
        rollback.post_payload_fingerprint(),
        vec![AdoptedReference::new(
            adopted.local_id(),
            adopted.id(),
            adopted.concrete_type_id(),
            ReferenceLayoutId(adopted.layout_id().value() ^ 1),
        )],
    );
    assert!(matches!(
        table.rollback_mutation(
            ReferenceMutationSource::reference(TYPE_A, source),
            None,
            &node_patches,
            &wrong_layout_rollback,
        ),
        Err(ReferenceTableError::AdoptionIdentityChanged { reference_id })
            if reference_id == adopted.id()
    ));
    let wrong_type_rollback = super::mutation::ReferenceMutationRollback::new(
        rollback.owner(),
        rollback.revision(),
        rollback.source(),
        rollback.pre_payload_fingerprint(),
        rollback.post_payload_fingerprint(),
        vec![AdoptedReference::new(
            adopted.local_id(),
            adopted.id(),
            adopted.concrete_type_id() ^ 1,
            adopted.layout_id(),
        )],
    );
    assert!(matches!(
        table.rollback_mutation(
            ReferenceMutationSource::reference(TYPE_A, source),
            None,
            &node_patches,
            &wrong_type_rollback,
        ),
        Err(ReferenceTableError::AdoptionIdentityChanged { reference_id })
            if reference_id == adopted.id()
    ));
    table
        .rollback_mutation(
            ReferenceMutationSource::reference(TYPE_A, source),
            None,
            &node_patches,
            rollback,
        )
        .unwrap();
}
