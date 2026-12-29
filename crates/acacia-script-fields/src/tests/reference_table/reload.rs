const OTHER_SCRIPT: u64 = 0x52;
const TYPE_C: u64 = 0xc3;

fn fixed_reference(name: &str) -> FieldEntry {
    FieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        type_tag: FIELD_TAG_REFERENCE_RID,
        ecs_offset: 0,
        name: name.to_owned(),
    }
}

/// The fixture with a second script, whose field alone brings a contract and
/// the reference type that implements it. The contract is the first by name, so
/// the others have other IDs than in the fixture.
fn two_script_metadata() -> FieldMapMetadata {
    let mut metadata = fixture_metadata();
    metadata.script_types.push(field_blob(
        OTHER_SCRIPT,
        8,
        vec![fixed_reference("Effect")],
        Vec::new(),
        Vec::new(),
    ));
    metadata.reference_types.push(ReferenceTypeEntry {
        full_name: "Game.EffectC".to_owned(),
        factory_eligible: true,
        field_blob: field_blob(TYPE_C, 8, vec![fixed_reference("Then")], Vec::new(), Vec::new()),
    });
    metadata.reference_contracts.insert(
        0,
        ReferenceContract {
            declared_type: "Game.IEffect".to_owned(),
            implementers: vec![ReferenceImplementer {
                full_name: "Game.EffectC".to_owned(),
                type_id: TYPE_C,
            }],
        },
    );
    for binding in &mut metadata.reference_bindings {
        binding.contract_id.0 += 1;
    }
    for (owner_kind, owner_type_id, field_name) in [
        (SerializedTypeOwnerKind::Script, OTHER_SCRIPT, "Effect"),
        (SerializedTypeOwnerKind::Reference, TYPE_C, "Then"),
    ] {
        metadata.reference_bindings.push(ReferenceBinding {
            owner_kind,
            owner_type_id,
            field_name: field_name.to_owned(),
            role: ReferenceFieldRole::Fixed,
            contract_id: ReferenceContractId(0),
        });
    }
    seal(metadata)
}

fn seal(metadata: FieldMapMetadata) -> FieldMapMetadata {
    crate::field_map::reflection::seal_field_map_metadata_layout_fingerprints(metadata).expect("seal the metadata")
}

/// Whether a reload from `active` to `next` keeps the references.
fn reloads(active: &FieldMapMetadata, next: &FieldMapMetadata) -> bool {
    FieldMapResource::from_metadata(active.clone())
        .validate_reference_reload_compatibility(&FieldMapResource::from_metadata(next.clone()))
        .is_ok()
}

#[test]
fn a_script_brings_and_takes_the_reference_types_of_its_fields() {
    let one = fixture_metadata();
    let both = two_script_metadata();

    assert!(reloads(&both, &one));
    assert!(reloads(&one, &both));

    let mut renamed = both.clone();
    renamed.script_types[1].type_id += 1;
    for binding in &mut renamed.reference_bindings {
        if binding.owner_type_id == OTHER_SCRIPT {
            binding.owner_type_id += 1;
        }
    }
    assert!(reloads(&both, &seal(renamed)));
}

#[test]
fn a_script_whose_layout_changed_may_add_or_remove_reference_fields() {
    let base = fixture_metadata();
    let mut added = two_script_metadata();
    // Move OTHER_SCRIPT's Effect field onto the first script (whose layout then changes).
    let added_field = FieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        type_tag: FIELD_TAG_REFERENCE_RID,
        ecs_offset: 8,
        name: "ExtraEffect".to_owned(),
    };
    added.script_types[0].blob_size = 16;
    added.script_types[0].default_blob.resize(16, 0);
    added.script_types[0].fields.push(added_field);
    added.script_types.pop();
    added
        .reference_bindings
        .retain(|binding| binding.owner_type_id != OTHER_SCRIPT);
    let script_type_id = added.script_types[0].type_id;
    added.reference_bindings.push(ReferenceBinding {
        owner_kind: SerializedTypeOwnerKind::Script,
        owner_type_id: script_type_id,
        field_name: "ExtraEffect".to_owned(),
        role: ReferenceFieldRole::Fixed,
        contract_id: ReferenceContractId(0),
    });
    let added = seal(added);

    assert!(reloads(&base, &added));
    assert!(reloads(&added, &base));
}

#[test]
fn a_change_to_what_both_scripts_share_is_refused() {
    let one = fixture_metadata();
    let both = two_script_metadata();

    let mut fewer_implementers = both.clone();
    fewer_implementers.reference_contracts[1].implementers.pop();
    let fewer_implementers = seal(fewer_implementers);
    assert!(!reloads(&one, &fewer_implementers));
    assert!(!reloads(&fewer_implementers, &one));

    let mut other_contract = both.clone();
    other_contract.reference_bindings[0].contract_id = ReferenceContractId(2);
    let other_contract = seal(other_contract);
    assert!(!reloads(&one, &other_contract));
    assert!(!reloads(&other_contract, &one));

    let mut other_default = both.clone();
    other_default.reference_types[1].field_blob.default_blob = vec![1, 0, 0, 0];
    let other_default = seal(other_default);
    assert!(!reloads(&one, &other_default));

    let mut other_layout = both;
    other_layout.reference_types[1].field_blob.fields[0].name = "Force".to_owned();
    assert!(!reloads(&one, &seal(other_layout)));

    let mut without_the_binding = one.clone();
    without_the_binding.reference_bindings.remove(0);
    assert!(!reloads(&one, &without_the_binding), "an invalid schema agrees with none");
}

fn schema_of(metadata: &FieldMapMetadata) -> Arc<ReferenceSchema> {
    FieldMapResource::from_metadata(metadata.clone()).reference_schema()
}

/// The one table that `schema` changes in `world`, put into its place.
fn reload_table(world: &mut World, schema: &Arc<ReferenceSchema>) {
    let mut changed = ScriptReferenceTable::after_reload(world, schema).expect("the rows fit the schema");
    assert_eq!(changed.len(), 1);
    let (entity, table) = changed.remove(0);
    *world.get_component_mut::<ScriptReferenceTable>(entity).unwrap() = table;
}

#[test]
fn a_table_keeps_the_rows_of_a_script_that_went() {
    let both = schema_of(&two_script_metadata());
    let one = schema();
    let mut world = World::new();
    ScriptReferenceTable::register(&mut world);
    let entity = world.spawn();
    let mut table = ScriptReferenceTable::new(Arc::clone(&both));
    let leaf = table.insert(TYPE_B, payload_b(7)).unwrap();
    let root = table
        .insert(
            TYPE_A,
            payload_a(Targets {
                fixed: leaf.value(),
                ..Default::default()
            }),
        )
        .unwrap();
    let last = table.create(TYPE_C).unwrap();
    let first = table
        .insert(
            TYPE_C,
            ReferencePayload::new(last.value().to_le_bytes().to_vec(), BTreeMap::new()),
        )
        .unwrap();
    let rows = |table: &ScriptReferenceTable| {
        table
            .iter()
            .map(|(id, entry)| (id, entry.concrete_type_id(), entry.payload().clone()))
            .collect::<Vec<_>>()
    };
    let before = rows(&table);
    let owner = table.owner();
    world.add_component(entity, table);

    assert_eq!(ScriptReferenceTable::after_reload(&world, &both).unwrap().len(), 0);
    reload_table(&mut world, &one);

    {
        let mut table = world.get_component_mut::<ScriptReferenceTable>(entity).unwrap();
        assert_eq!(rows(&table), before);
        assert_eq!(table.owner(), owner);
        let mark = table.mark(&[table.root(root).unwrap(), table.root(first).unwrap()]).unwrap();
        assert!([leaf, root, last, first].into_iter().all(|id| mark.is_reachable(id)));
        let added = table.insert(TYPE_B, payload_b(8)).expect("the script that stays goes on");
        table.remove(added).unwrap();
    }
    assert_eq!(
        ScriptReferenceTable::after_reload(&world, &one).unwrap().len(),
        0,
        "a reload that changes nothing leaves the table"
    );

    reload_table(&mut world, &both);

    let table = world.get_component::<ScriptReferenceTable>(entity).unwrap();
    assert_eq!(rows(&table), before);
    assert_eq!(table.schema(), &both);
    table.validate_graph().unwrap();
}

#[test]
fn a_row_is_never_read_with_another_layout() {
    let mut world = World::new();
    ScriptReferenceTable::register(&mut world);
    let entity = world.spawn();
    let mut table = ScriptReferenceTable::new(schema_of(&two_script_metadata()));
    table.create(TYPE_C).unwrap();
    world.add_component(entity, table);
    reload_table(&mut world, &schema());

    let mut changed = two_script_metadata();
    changed.reference_types[2].field_blob.fields[0].name = "Next".to_owned();
    for binding in &mut changed.reference_bindings {
        if binding.owner_type_id == TYPE_C {
            binding.field_name = "Next".to_owned();
        }
    }
    let changed = schema_of(&seal(changed));

    let error = ScriptReferenceTable::after_reload(&world, &changed).unwrap_err();
    assert!(error.to_string().contains("Game.EffectC"), "{error}");
    assert_eq!(
        error,
        ReferenceTableError::ReferenceLayoutChanged {
            concrete_type_id: TYPE_C,
            full_name: "Game.EffectC".to_owned(),
            previous: schema_of(&two_script_metadata()).reference_layout_id(TYPE_C).unwrap(),
            next: changed.reference_layout_id(TYPE_C).unwrap(),
        }
    );
}

#[test]
fn live_reference_rid_conversion_validates_contract_against_reference_table() {
    let metadata = two_script_metadata();
    let field_map = FieldMapResource::from_metadata(metadata.clone());
    let mut table = ScriptReferenceTable::new(field_map.reference_schema());
    let rid_c = table.create(TYPE_C).unwrap();
    let rid_b = table.insert(TYPE_B, payload_b(7)).unwrap();
    let script_entry = field_map.get_by_id(OTHER_SCRIPT).unwrap();
    let old_types = field_map.live_field_types_for_script(OTHER_SCRIPT).unwrap();

    let matching = acacia_binary::Table::from([(
        "Effect".to_owned(),
        acacia_binary::Value::Integer(rid_c.value() as i64),
    )]);
    let mut blob = vec![0u8; 8];
    let fallbacks = crate::field_map::apply_live_value_table_to_blob(
        &matching,
        script_entry,
        &field_map,
        &old_types,
        Some(&table),
        &mut blob,
    )
    .unwrap();
    assert!(fallbacks.is_empty());
    assert_eq!(u64::from_le_bytes(blob.try_into().unwrap()), rid_c.value());

    let mismatched = acacia_binary::Table::from([(
        "Effect".to_owned(),
        acacia_binary::Value::Integer(rid_b.value() as i64),
    )]);
    let mut blob = vec![0u8; 8];
    let fallbacks = crate::field_map::apply_live_value_table_to_blob(
        &mismatched,
        script_entry,
        &field_map,
        &old_types,
        Some(&table),
        &mut blob,
    )
    .unwrap();
    assert_eq!(u64::from_le_bytes(blob.try_into().unwrap()), 0);
    assert_eq!(fallbacks.len(), 1);
    assert_eq!(fallbacks[0].field, "Effect");
    assert_eq!(fallbacks[0].to_type, "[Reference] Game.IEffect");
}
