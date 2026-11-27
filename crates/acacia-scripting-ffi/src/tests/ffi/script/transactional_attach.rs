use super::support::*;

#[test]
fn standalone_attachment_saves_its_live_fields_without_the_scripting_plugin() {
    let mut world = setup_world();
    world.remove_resource::<ManagedScriptStore>();
    let entry = acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: TYPE_ID.0,
        layout_fingerprint: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_I32,
            ecs_offset: 0,
            name: "Count".to_owned(),
        }],
        dynamic_fields: Vec::new(),
        default_blob: 11i32.to_le_bytes().to_vec(),
        dynamic_defaults: Vec::new(),
    })
    .unwrap();
    let fingerprint = entry.layout_fingerprint;
    let mut field_map = FieldMapResource::from_entries(vec![entry]);
    field_map.register_name(FIELD_MAP_SCRIPT_NAME.to_owned(), TYPE_ID.0);
    world.insert_resource(field_map);
    acacia_node::ensure_node_runtime(&mut world);
    let entity = acacia_node::create_node(&mut world, acacia_node::NodeDimension::General);
    world.assign_id(entity);
    PendingScriptFields::register(&mut world);
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(
        FIELD_MAP_SCRIPT_NAME.to_owned(),
        authored_fields("Count = 29\n"),
    );
    world.add_component(entity, pending);

    enter_world(&mut world, |scope| {
        assert_eq!(
            register_type_with_metadata(TYPE_ID, FIELD_MAP_SCRIPT_NAME, fingerprint),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_script_attach(entity.into(), TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        let saved = scope.with_mut(|world| {
            acacia_node::save_node(
                world,
                &world.resource::<acacia_node::NodeComponentRegistry>(),
                uuid::Uuid::from_u128(0xA77A),
                "Standalone attachment",
                &[entity],
            )
            .unwrap()
        });
        assert_eq!(
            saved.nodes[0].scripts[FIELD_MAP_SCRIPT_NAME]["Count"].as_integer(),
            Some(29)
        );
    })
    .expect("no world is bound");
}

#[test]
fn attach_with_lifecycle_callbacks_rejects_missing_managed_dispatcher() {
    let mut world = World::new();
    world.insert_resource(ScriptDispatcher::new());
    world.insert_resource(ManagedScriptStore::new());
    enter_world(&mut world, |scope| {
        let field_map_entry =
            acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
                network_schema_id: 0,
                type_id: TYPE_ID.0,
                layout_fingerprint: 0,
                blob_size: 4,
                blob_alignment: 4,
                fields: vec![FieldEntry {
                    former_names: Vec::new(),
                    replication: Default::default(),
                    type_tag: DYNAMIC_TAG_I32,
                    ecs_offset: 0,
                    name: "Count".to_owned(),
                }],
                dynamic_fields: vec![DynamicFieldEntry {
                    former_names: Vec::new(),
                    replication: Default::default(),
                    kind: DynamicFieldKind::Scalar,
                    element_tag: 0,
                    key_tag: 0,
                    value_tag: DYNAMIC_TAG_STRING,
                    name: "Label".to_owned(),
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                }],
                default_blob: 11i32.to_le_bytes().to_vec(),
                dynamic_defaults: Vec::new(),
            })
            .expect("seal missing-dispatch attach field map");
        let layout_fingerprint = field_map_entry.layout_fingerprint;
        scope.with_mut(|world| {
            world.insert_resource(FieldMapResource::from_entries(vec![field_map_entry]))
        });
        assert_eq!(
            register_type_with_metadata(TYPE_ID, FIELD_MAP_SCRIPT_NAME, layout_fingerprint),
            StatusCode::Ok
        );
        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        scope.with_mut(PendingScriptFields::register);
        let mut pending = PendingScriptFields::default();
        let field_payload = authored_fields("Count = 29\nLabel = \"must-not-materialize\"\n");
        pending.insert_authored_fields(FIELD_MAP_SCRIPT_NAME.to_owned(), field_payload.clone());
        scope.with_mut(|world| world.add_component(native_entity, pending));

        let dispatch_revision =
            scope.with_mut(|world| world.resource::<ScriptTypeMap>().dispatch_revision());
        scope.with_mut(|world| {
            world.insert_resource(crate::systems::ScriptDispatchIndex::empty(
                dispatch_revision,
            ));
        });

        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::InternalError
        );
        scope.with_mut(|world| {
            assert!(
                !world
                    .resource::<ManagedScriptStore>()
                    .contains(native_entity, ScriptTypeId::from(TYPE_ID))
            );
        });
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<crate::systems::ScriptDispatchIndex>()
                    .is_empty()
            );
        });
        assert_eq!(collect_handles(entity), (StatusCode::Ok, Vec::new()));
        scope.with_mut(|world| {
            let pending = world.get_component::<PendingScriptFields>(native_entity);
            assert_eq!(
                pending
                    .as_deref()
                    .and_then(|pending| pending.scripts.get(FIELD_MAP_SCRIPT_NAME))
                    .map(Vec::as_slice),
                Some(field_payload.as_slice())
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn managed_play_teardown_barrier_rejects_attach_without_partial_storage() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        let script_type_id = ScriptTypeId::from(TYPE_ID);
        scope.with_mut(|world| {
            crate::systems::begin_managed_play_teardown(world, &[(native_entity, script_type_id)])
                .expect("begin managed play teardown barrier");
        });

        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::InternalError
        );
        scope.with_mut(|world| {
            assert!(
                world
                    .get_resource::<ManagedScriptStore>()
                    .is_none_or(|store| !store.contains(native_entity, script_type_id))
            );
        });
        assert_eq!(AWAKE_COUNT.with(Cell::get), 0);
        assert_eq!(ENABLE_COUNT.with(Cell::get), 0);

        scope.with_mut(crate::systems::end_managed_play_teardown);
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        assert_eq!(AWAKE_COUNT.with(Cell::get), 1);
        assert_eq!(ENABLE_COUNT.with(Cell::get), 1);
    })
    .expect("no world is bound");
}
