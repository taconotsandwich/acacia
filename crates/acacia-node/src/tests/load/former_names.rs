#[cfg(feature = "managed-scripting")]
#[test]
fn renamed_reference_fields_and_aggregate_leaves_load_from_former_keys_and_save_current_ones() {
    let mut metadata = missing_type_reference_metadata();
    let script_layout = &mut metadata.script_types[0];
    script_layout.fields[0].former_names = vec!["OldRoot".to_string()];
    for field in &mut script_layout.dynamic_fields {
        for leaf in &mut field.element_layout {
            leaf.former_names = vec![format!("Old{}", leaf.path)];
        }
    }
    metadata.reference_types[0]
        .field_blob
        .dynamic_fields
        .iter_mut()
        .find(|field| field.name == "Array")
        .unwrap()
        .former_names = vec!["OldArray".to_string()];

    let mut source = valid_reference_node_file();
    let node = &mut source.nodes[0];
    let script = node
        .scripts
        .get_mut(REFERENCE_SCRIPT_NAME)
        .and_then(acacia_binary::Value::as_table_mut)
        .unwrap();
    let root = script.remove("Root").unwrap();
    script.insert("OldRoot".to_string(), root);
    for element in script
        .get_mut("AggregateSet")
        .and_then(acacia_binary::Value::as_array_mut)
        .unwrap()
    {
        let element = element.as_table_mut().unwrap();
        for leaf in ["Target", "Marker"] {
            let value = element.remove(leaf).unwrap();
            element.insert(format!("Old{leaf}"), value);
        }
    }
    let mut refs = crate::file::SerializedReferenceTable::new();
    for (rid, entry) in node.refs.entries() {
        let mut dynamic = entry.dynamic().clone();
        let array = dynamic.remove("Array").unwrap();
        dynamic.insert("OldArray".to_string(), array);
        let entry = crate::file::SerializedReferenceEntry::new(
            entry.type_id(),
            entry.fixed().to_vec(),
            dynamic,
        )
        .unwrap();
        refs.insert(rid, entry).unwrap();
    }
    node.refs = refs;

    let mut world = setup_world();
    install_script_field_map(&mut world, reference_holder_field_map(metadata));
    let loaded = load_node_file(&mut world, &setup_registry(), &source).unwrap();
    let entity = loaded.all_entities[0];
    let table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .unwrap();
    assert_eq!(
        table.len(),
        2,
        "roots stored under former keys keep their references reachable"
    );
    let first = table
        .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
        .unwrap();
    assert!(first.dynamic().contains_key("Array"));
    assert!(!first.dynamic().contains_key("OldArray"));

    let saved = save_node(
        &world,
        &setup_registry(),
        Uuid::from_u128(0x99),
        "Renamed",
        &[entity],
    )
    .unwrap();
    let node = &saved.nodes[0];
    let script = node.scripts[REFERENCE_SCRIPT_NAME].as_table().unwrap();
    assert_eq!(
        script
            .get("Root")
            .and_then(acacia_binary::Value::as_integer),
        Some(1)
    );
    assert!(!script.contains_key("OldRoot"));
    for element in script["AggregateSet"].as_array().unwrap() {
        let keys = element
            .as_table()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>();
        assert_eq!(keys, ["Marker", "Target"]);
    }
    assert_eq!(node.refs.len(), 2);
    for (_, entry) in node.refs.entries() {
        assert!(entry.dynamic().contains_key("Array"));
        assert!(!entry.dynamic().contains_key("OldArray"));
    }
}
