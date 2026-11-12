use super::*;

/// A `[Reference] List<IForeignAbility>` script field holds an implementation declared in
/// ScriptPackageAssembly. The test assembly stores it through its public fields, and it
/// round-trips through a saved and packed node as the package's own type.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn managed_reference_from_another_assembly_round_trips_through_its_public_fields() {
    const SCRIPT_NAME: &str = "ScriptTestAssembly.ForeignReferenceScript";
    const REFERENCE_NAME: &str = "ScriptPackageAssembly.ForeignAbility";
    const STORED_POWER: i32 = 7;
    const COMPLETE_OBSERVATION: i32 = (1 << 4) - 1;

    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    crate::retain_managed_pinvoke_exports();
    let scripts_dir = build_managed_reference_scripts();
    let field_map = acacia_scripting_core::field_map::load_named_field_map(scripts_dir.path())
        .expect("load Weaver-authored ScriptTestAssembly metadata");
    let script_layout = field_map
        .get_by_name(SCRIPT_NAME)
        .expect("ForeignReferenceScript metadata")
        .clone();
    let reference_layout = field_map
        .reference_type_by_name(REFERENCE_NAME)
        .expect("the consumer describes the package implementation")
        .field_blob
        .clone();
    let stored_names: Vec<&str> = reference_layout
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .chain(
            reference_layout
                .dynamic_fields
                .iter()
                .map(|field| field.name.as_str()),
        )
        .collect();
    assert_eq!(stored_names, vec!["Power"], "only public fields are stored");

    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    app.world.insert_resource(field_map);
    let registry = acacia_node::NodeComponentRegistry::new();
    let load = acacia_node::load::load_node_file(&mut app.world, &registry, &foreign_node_file())
        .expect("load foreign reference node");
    let source = load.root_entities[0];
    assert!(
        crate::setup_managed_play(&mut app, scripts_dir.path())
            .expect("initialize managed play runtime")
    );

    let source_state = foreign_script_state(&app.world, source, &script_layout);
    assert_eq!(source_state, (COMPLETE_OBSERVATION, 1));
    let source_snapshot = managed_reference_table_snapshot(&app.world, source);
    assert_eq!(source_snapshot.entries.len(), 1);
    assert_eq!(source_snapshot.entries[0].1, reference_layout.type_id);
    assert_eq!(
        foreign_power(
            &app.world,
            source,
            source_snapshot.entries[0].0,
            &reference_layout
        ),
        STORED_POWER
    );

    let saved = acacia_node::save_node(
        &app.world,
        &registry,
        uuid::Uuid::new_v4(),
        "foreign-reference-round-trip",
        &[source],
    )
    .expect("save live foreign reference node");
    let text = acacia_node::to_toml_string(&saved).expect("serialize foreign reference node text");
    let text_file = acacia_node::parse_node_file(&text).expect("parse foreign reference node text");
    let packed =
        acacia_node::binary::write_binary(&text_file).expect("pack foreign reference node");
    let packed_file =
        acacia_node::binary::read_binary(&packed).expect("read packed foreign reference node");
    assert_eq!(packed_file, text_file);
    assert_eq!(packed_file.nodes[0].refs.len(), 1);
    let round_trip =
        acacia_node::instantiate_node_file(&mut app.world, &registry, &packed_file, None)
            .expect("instantiate packed foreign reference node");
    let packed_entity = round_trip.root_entities[0];
    let packed_attach = attach_pending_managed_scripts_report(&mut app.world);
    assert_eq!(packed_attach.attached, 1);
    assert_eq!(packed_attach.failed, 0);
    assert_eq!(
        foreign_script_state(&app.world, packed_entity, &script_layout),
        (COMPLETE_OBSERVATION, 2)
    );
    let packed_snapshot = managed_reference_table_snapshot(&app.world, packed_entity);
    assert_eq!(packed_snapshot.entries.len(), 1);
    assert_eq!(packed_snapshot.entries[0].1, reference_layout.type_id);
    assert_eq!(packed_snapshot.entries[0].3, source_snapshot.entries[0].3);

    for entity in [source, packed_entity] {
        assert!(app.world.despawn(entity));
    }
    assert_eq!(
        crate::teardown_managed_play(&mut app.world).expect("shutdown managed play runtime"),
        0
    );
}

#[cfg(not(target_arch = "wasm32"))]
fn foreign_node_file() -> acacia_node::file::NodeFile {
    let mut scripts = acacia_binary::Table::new();
    scripts.insert(
        "ScriptTestAssembly.ForeignReferenceScript".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    acacia_node::file::NodeFile {
        header: acacia_node::file::NodeHeader {
            id: uuid::Uuid::new_v4(),
            name: "foreign-reference".to_string(),
            format_version: 1,
            settings: acacia_node::file::NodeSettings::default(),
        },
        nodes: vec![acacia_node::file::NodeData {
            id: uuid::Uuid::new_v4(),
            name: "ForeignReference".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            transform_3d: None,
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts,
            refs: acacia_node::file::SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }],
    }
}

/// The script's `(Observation, AwakeCount)`.
#[cfg(not(target_arch = "wasm32"))]
fn foreign_script_state(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    layout: &acacia_scripting_core::field_map::FieldBlobEntry,
) -> (i32, i32) {
    let store = world.resource::<acacia_scripting_core::ManagedScriptStore>();
    let entry = store
        .get(entity, acacia_scripting_core::ScriptTypeId(layout.type_id))
        .expect("ForeignReferenceScript managed storage");
    let fixed = entry.fixed_fields();
    let read = |name: &str| {
        let offset = usize::from(
            layout
                .fields
                .iter()
                .find(|field| field.name == name)
                .unwrap_or_else(|| panic!("missing {name} field metadata"))
                .ecs_offset,
        );
        i32::from_le_bytes(fixed[offset..offset + 4].try_into().unwrap())
    };
    (read("Observation"), read("AwakeCount"))
}

#[cfg(not(target_arch = "wasm32"))]
fn foreign_power(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    reference_id: u64,
    layout: &acacia_scripting_core::field_map::FieldBlobEntry,
) -> i32 {
    let offset = usize::from(
        layout
            .fields
            .iter()
            .find(|field| field.name == "Power")
            .expect("ForeignAbility.Power metadata")
            .ecs_offset,
    );
    let id = acacia_scripting_core::ReferenceId::new(reference_id).expect("valid reference ID");
    let table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .expect("entity must carry a script reference table");
    let fixed = table.get(id).expect("reference entry must exist").fixed();
    i32::from_le_bytes(fixed[offset..offset + 4].try_into().unwrap())
}
