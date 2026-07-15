use super::*;

#[test]
fn catalog_discovers_only_replicated_rows_in_sorted_order() {
    let replicated = script_entry(SCRIPT_TYPE_ID, true);
    let local = script_entry(10, false);
    let types = type_map(&[replicated.clone(), local.clone()]);
    let field_map = FieldMapResource::from_entries(vec![replicated, local]);

    let catalog = discover_script_replication_catalog(&field_map, &types).unwrap();

    assert_eq!(catalog.schema().rows().len(), 1);
    assert_eq!(catalog.schema().rows()[0].script_type_id, SCRIPT_TYPE_ID);
    assert!(catalog.record(10).is_none());
    let record = catalog.record(SCRIPT_TYPE_ID).unwrap();
    assert_eq!(
        record
            .fields()
            .iter()
            .map(|field| (field.field_id().get(), field.canonical_name()))
            .collect::<Vec<_>>(),
        vec![(1, "Health"), (3, "Name")]
    );
    assert_ne!(catalog.registration_revision(), 0);
}

#[test]
fn catalog_requires_exact_committed_type_and_layout_sets() {
    let entry = script_entry(SCRIPT_TYPE_ID, true);
    let field_map = FieldMapResource::from_entries(vec![entry.clone()]);
    let empty = ScriptTypeMap::new();
    assert_eq!(
        discover_script_replication_catalog(&field_map, &empty),
        Err(ScriptReplicationError::MissingRuntimeScript {
            script_type_id: SCRIPT_TYPE_ID
        })
    );

    let mut wrong = ScriptTypeMap::new();
    wrong.register(
        ScriptTypeId(SCRIPT_TYPE_ID),
        "Wrong".to_owned(),
        entry.layout_fingerprint + 1,
        CallbackMask::NONE,
    );
    assert!(matches!(
        discover_script_replication_catalog(&field_map, &wrong),
        Err(ScriptReplicationError::LayoutMismatch { .. })
    ));

    let mut extra = type_map(std::slice::from_ref(&entry));
    extra.register(ScriptTypeId(99), "Extra".to_owned(), 1, CallbackMask::NONE);
    assert_eq!(
        discover_script_replication_catalog(&field_map, &extra),
        Err(ScriptReplicationError::MissingMetadataScript { script_type_id: 99 })
    );
}

#[test]
fn catalog_rejects_collapsed_script_metadata_identities() {
    let entry = script_entry(SCRIPT_TYPE_ID, true);
    let types = type_map(std::slice::from_ref(&entry));
    let duplicate = FieldMapResource::from_entries(vec![entry.clone(), entry.clone()]);
    assert!(matches!(
        discover_script_replication_catalog(&duplicate, &types),
        Err(ScriptReplicationError::InvalidMetadata(message))
            if message.contains("repeats canonical type ID")
    ));

    let mut aliased = entry;
    let second = script_entry(SCRIPT_TYPE_ID + 1, false);
    aliased.type_aliases.push(second.type_id);
    let types = type_map(&[aliased.clone(), second.clone()]);
    let collision = FieldMapResource::from_entries(vec![aliased, second]);
    assert!(matches!(
        discover_script_replication_catalog(&collision, &types),
        Err(ScriptReplicationError::InvalidMetadata(message))
            if message.contains("also registered as an alias")
    ));
}

#[test]
fn catalog_schema_binds_the_transitive_required_script_composition() {
    let root = script_entry(SCRIPT_TYPE_ID, true);
    let required = script_entry(SCRIPT_TYPE_ID + 1, false);
    let field_map = FieldMapResource::from_entries(vec![root.clone(), required.clone()]);
    let without_requirement = type_map(&[root.clone(), required.clone()]);
    let without_requirement =
        discover_script_replication_catalog(&field_map, &without_requirement).unwrap();

    let mut with_requirement = type_map(&[root, required]);
    with_requirement.set_required_components(
        ScriptTypeId(SCRIPT_TYPE_ID),
        vec![ScriptTypeId(SCRIPT_TYPE_ID + 1)],
    );
    let with_requirement =
        discover_script_replication_catalog(&field_map, &with_requirement).unwrap();

    assert_ne!(
        without_requirement
            .record(SCRIPT_TYPE_ID)
            .unwrap()
            .network_schema_id(),
        with_requirement
            .record(SCRIPT_TYPE_ID)
            .unwrap()
            .network_schema_id()
    );
    assert_eq!(
        with_requirement.schema().rows()[0].network_schema_id,
        with_requirement
            .record(SCRIPT_TYPE_ID)
            .unwrap()
            .network_schema_id()
            .get()
    );
}

#[test]
fn catalog_projects_replicated_dependencies_through_local_requirements() {
    let root = script_entry(SCRIPT_TYPE_ID, true);
    let helper = script_entry(SCRIPT_TYPE_ID + 1, false);
    let leaf = script_entry(SCRIPT_TYPE_ID + 2, true);
    let mut types = type_map(&[root.clone(), helper.clone(), leaf.clone()]);
    types.set_required_components(
        ScriptTypeId(root.type_id),
        vec![ScriptTypeId(helper.type_id)],
    );
    types.set_required_components(
        ScriptTypeId(helper.type_id),
        vec![ScriptTypeId(leaf.type_id)],
    );
    let field_map = FieldMapResource::from_entries(vec![root.clone(), helper, leaf.clone()]);

    let catalog = discover_script_replication_catalog(&field_map, &types).unwrap();

    assert_eq!(
        catalog.replicated_requirements(root.type_id),
        &[leaf.type_id]
    );
    assert!(catalog.replicated_requirements(leaf.type_id).is_empty());
}

#[test]
fn catalog_schema_binds_a_non_replicated_required_script_layout() {
    let baseline_required = script_entry(SCRIPT_TYPE_ID + 1, false);
    let mut changed_required = baseline_required.clone();
    changed_required.fields[0].type_tag = DYNAMIC_TAG_U32;
    changed_required.layout_fingerprint =
        canonical_script_layout_fingerprint(&changed_required).unwrap();
    changed_required.network_schema_id = canonical_network_schema_id(&changed_required).unwrap();
    assert_ne!(
        baseline_required.layout_fingerprint,
        changed_required.layout_fingerprint
    );
    assert_eq!(baseline_required.network_schema_id, 0);
    assert_eq!(changed_required.network_schema_id, 0);

    let baseline = catalog_with_required_entry(baseline_required);
    let changed = catalog_with_required_entry(changed_required);

    assert_ne!(
        baseline.record(SCRIPT_TYPE_ID).unwrap().network_schema_id(),
        changed.record(SCRIPT_TYPE_ID).unwrap().network_schema_id()
    );
    assert_ne!(baseline.schema().digest(), changed.schema().digest());
}

#[test]
fn catalog_schema_binds_a_non_replicated_required_script_fixed_default() {
    let baseline_required = script_entry(SCRIPT_TYPE_ID + 1, false);
    let mut changed_required = baseline_required.clone();
    changed_required.default_blob[0..4].copy_from_slice(&37i32.to_le_bytes());
    assert_eq!(
        baseline_required.layout_fingerprint,
        changed_required.layout_fingerprint
    );
    assert_eq!(
        baseline_required.network_schema_id,
        changed_required.network_schema_id
    );

    let baseline = catalog_with_required_entry(baseline_required);
    let changed = catalog_with_required_entry(changed_required);

    assert_ne!(
        baseline.record(SCRIPT_TYPE_ID).unwrap().network_schema_id(),
        changed.record(SCRIPT_TYPE_ID).unwrap().network_schema_id()
    );
    assert_ne!(baseline.schema().digest(), changed.schema().digest());
}

#[test]
fn catalog_schema_canonicalizes_and_binds_required_dynamic_defaults() {
    let alpha = DynamicFieldDefault {
        name: "Alpha".to_owned(),
        bytes: string_payload("first"),
    };
    let zeta = DynamicFieldDefault {
        name: "Zeta".to_owned(),
        bytes: string_payload("last"),
    };
    let canonical = local_required_with_dynamic_defaults(vec![alpha.clone(), zeta.clone()]);
    let reordered = local_required_with_dynamic_defaults(vec![zeta, alpha]);
    let mut changed = canonical.clone();
    changed.dynamic_defaults[0].bytes = string_payload("changed");

    let canonical = catalog_with_required_entry(canonical);
    let reordered = catalog_with_required_entry(reordered);
    let changed = catalog_with_required_entry(changed);

    assert_eq!(
        canonical
            .record(SCRIPT_TYPE_ID)
            .unwrap()
            .network_schema_id(),
        reordered
            .record(SCRIPT_TYPE_ID)
            .unwrap()
            .network_schema_id()
    );
    assert_eq!(canonical.schema().digest(), reordered.schema().digest());
    assert_ne!(
        canonical
            .record(SCRIPT_TYPE_ID)
            .unwrap()
            .network_schema_id(),
        changed.record(SCRIPT_TYPE_ID).unwrap().network_schema_id()
    );
    assert_ne!(canonical.schema().digest(), changed.schema().digest());
}

#[test]
fn required_composition_compiles_the_supported_deep_chain_iteratively() {
    let plan = compile_required_compositions([1], |script_type_id| {
        if script_type_id < MAX_SCRIPT_SCHEMA_ROWS as u64 {
            Ok(composition_node(script_type_id, vec![script_type_id + 1]))
        } else if script_type_id == MAX_SCRIPT_SCHEMA_ROWS as u64 {
            Ok(composition_node(script_type_id, Vec::new()))
        } else {
            Err(ScriptReplicationError::InvalidMetadata(
                "unexpected type".to_owned(),
            ))
        }
    })
    .unwrap();

    assert_eq!(plan.digests.len(), MAX_SCRIPT_SCHEMA_ROWS);
    assert!(plan.effective_schema_id(1, 7).is_ok());
}

#[test]
fn required_composition_is_deterministic_and_rejects_a_cycle() {
    let unordered = compile_required_compositions([1], |script_type_id| match script_type_id {
        1 => Ok(composition_node(1, vec![3, 2])),
        2 | 3 => Ok(composition_node(script_type_id, Vec::new())),
        _ => Err(ScriptReplicationError::InvalidMetadata(
            "unexpected type".to_owned(),
        )),
    })
    .unwrap();
    let ordered = compile_required_compositions([1], |script_type_id| match script_type_id {
        1 => Ok(composition_node(1, vec![2, 3])),
        2 | 3 => Ok(composition_node(script_type_id, Vec::new())),
        _ => Err(ScriptReplicationError::InvalidMetadata(
            "unexpected type".to_owned(),
        )),
    })
    .unwrap();
    assert_eq!(
        unordered.effective_schema_id(1, 17).unwrap(),
        ordered.effective_schema_id(1, 17).unwrap()
    );

    assert!(matches!(
        compile_required_compositions([1], |script_type_id| match script_type_id {
            1 => Ok(composition_node(1, vec![2])),
            2 => Ok(composition_node(2, vec![3])),
            3 => Ok(composition_node(3, vec![1])),
            _ => Err(ScriptReplicationError::InvalidMetadata(
                "unexpected type".to_owned(),
            )),
        }),
        Err(ScriptReplicationError::InvalidMetadata(message))
            if message.contains("cycle through")
    ));
}

#[test]
fn required_composition_compiles_shared_branches_once() {
    let mut calls = BTreeMap::<u64, usize>::new();
    let plan = compile_required_compositions([2, 1], |script_type_id| {
        *calls.entry(script_type_id).or_default() += 1;
        match script_type_id {
            1 => Ok(composition_node(1, vec![4, 3])),
            2 => Ok(composition_node(2, vec![3])),
            3 | 4 => Ok(composition_node(script_type_id, vec![5])),
            5 => Ok(composition_node(5, Vec::new())),
            _ => Err(ScriptReplicationError::InvalidMetadata(
                "unexpected type".to_owned(),
            )),
        }
    })
    .unwrap();

    assert_eq!(
        calls,
        BTreeMap::from([(1, 1), (2, 1), (3, 1), (4, 1), (5, 1)])
    );
    assert!(plan.effective_schema_id(1, 11).is_ok());
    assert!(plan.effective_schema_id(2, 13).is_ok());
}

#[test]
fn required_composition_binds_transitive_branch_changes_to_every_ancestor() {
    let before = compile_required_compositions([1, 2], |script_type_id| match script_type_id {
        1 => Ok(composition_node(1, vec![3, 4])),
        2 => Ok(composition_node(2, vec![3])),
        3 => Ok(composition_node(3, vec![5])),
        4..=6 => Ok(composition_node(script_type_id, Vec::new())),
        _ => Err(ScriptReplicationError::InvalidMetadata(
            "unexpected type".to_owned(),
        )),
    })
    .unwrap();
    let after = compile_required_compositions([1, 2], |script_type_id| match script_type_id {
        1 => Ok(composition_node(1, vec![3, 4])),
        2 => Ok(composition_node(2, vec![3])),
        3 => Ok(composition_node(3, vec![5])),
        5 => Ok(composition_node(5, vec![6])),
        4 | 6 => Ok(composition_node(script_type_id, Vec::new())),
        _ => Err(ScriptReplicationError::InvalidMetadata(
            "unexpected type".to_owned(),
        )),
    })
    .unwrap();

    assert_ne!(
        before.effective_schema_id(1, 11).unwrap(),
        after.effective_schema_id(1, 11).unwrap()
    );
    assert_ne!(
        before.effective_schema_id(2, 13).unwrap(),
        after.effective_schema_id(2, 13).unwrap()
    );
}

#[test]
fn catalog_rejects_missing_and_cyclic_required_script_graphs() {
    let root = script_entry(SCRIPT_TYPE_ID, true);
    let required = script_entry(SCRIPT_TYPE_ID + 1, false);
    let field_map = FieldMapResource::from_entries(vec![root.clone(), required.clone()]);

    let mut missing = type_map(&[root.clone(), required.clone()]);
    missing.set_required_components(
        ScriptTypeId(SCRIPT_TYPE_ID),
        vec![ScriptTypeId(SCRIPT_TYPE_ID + 2)],
    );
    assert!(matches!(
        discover_script_replication_catalog(&field_map, &missing),
        Err(ScriptReplicationError::InvalidMetadata(message))
            if message.contains("unregistered type")
    ));

    let mut cyclic = type_map(&[root, required]);
    cyclic.set_required_components(
        ScriptTypeId(SCRIPT_TYPE_ID),
        vec![ScriptTypeId(SCRIPT_TYPE_ID + 1)],
    );
    cyclic.set_required_components(
        ScriptTypeId(SCRIPT_TYPE_ID + 1),
        vec![ScriptTypeId(SCRIPT_TYPE_ID)],
    );
    assert!(matches!(
        discover_script_replication_catalog(&field_map, &cyclic),
        Err(ScriptReplicationError::InvalidMetadata(message))
            if message.contains("cycle")
    ));
}

#[test]
fn record_id_namespaces_native_and_script_types() {
    let raw = 42;
    let native = ReplicatedRecordId::native(ReplicatedTypeId(raw)).unwrap();
    let script = ReplicatedRecordId::script(raw).unwrap();
    assert_ne!(native, script);
    assert_eq!(native.value(), script.value());
    assert!(ReplicatedRecordId::native(ReplicatedTypeId(0)).is_err());
    assert!(ReplicatedRecordId::script(0).is_err());
}
