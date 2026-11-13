use super::*;
use acacia_script_rs::replication::script_field_metadata;

#[test]
fn shared_contract_replicates_between_native_and_managed_storage_with_different_layouts() {
    let mut native = Fixture::new(false);
    let native_entry = native.registry.iter().next().unwrap();
    let mut metadata = script_field_metadata(native_entry).unwrap();
    let wire_type = native_entry.network_type_id();
    metadata.type_id = MANAGED.0;
    metadata.fields[0].ecs_offset = 8;
    metadata.fields.push(FieldEntry {
        former_names: Vec::new(),
        type_tag: DYNAMIC_TAG_I32,
        replication: ReplicationPolicy::NONE,
        ecs_offset: 0,
        name: "ClientFrame".into(),
    });
    metadata.blob_size = 16;
    metadata.blob_alignment = 8;
    metadata.default_blob = vec![0; 16];
    metadata.default_blob[..4].copy_from_slice(&77i32.to_le_bytes());
    metadata
        .dynamic_fields
        .retain(|field| field.replication.replicated);
    metadata.dynamic_defaults.clear();
    metadata = seal_script_layout_fingerprint(metadata).unwrap();
    let mut types = ScriptTypeMap::new();
    types.register(
        MANAGED,
        "Client.PlayerView".into(),
        metadata.layout_fingerprint,
        CallbackMask::NONE,
    );
    types.register_network_contract(MANAGED, wire_type).unwrap();
    types.register_field_blob(MANAGED, 16, 8, 16);
    let mut managed = World::new();
    PendingScriptFields::register(&mut managed);
    ScriptReferenceTable::register(&mut managed);
    managed.insert_resource(types);
    managed.insert_resource(FieldMapResource::from_entries(vec![metadata]));
    managed.insert_resource(ManagedScriptStore::new());
    managed.insert_resource(ScriptStorageEpoch::default());
    managed.insert_resource(NetworkEntityMappings::new());
    managed.insert_resource(NetworkEntityRegistry::new());
    managed.register_component::<acacia_net::authority::NetworkOwner>("NetworkOwner");
    let catalog = discover_world_script_replication_catalog(&managed).unwrap();
    assert_eq!(native.catalog.schema(), catalog.schema());
    let native_local_type = native.registry.iter().next().unwrap().type_id().0;
    assert_ne!(native_local_type, MANAGED.0);
    assert_ne!(
        native
            .catalog
            .record(native_local_type)
            .unwrap()
            .layout_id(),
        catalog.record(MANAGED.0).unwrap().layout_id()
    );

    let entity = native.spawn(120, false);
    let transport = bridge();
    let mut server = EcsIrServerReplication::new();
    emit(&mut server, &mut native, &transport);
    let batch = take_batch(&transport);
    let network_entity = native
        .world
        .resource::<NetworkEntityRegistry>()
        .id_for(entity)
        .unwrap();
    let mut client = EcsIrClientReplication::default();
    client
        .apply_snapshot(&mut managed, PEER, &catalog, &batch)
        .unwrap();
    let replica = managed
        .resource::<NetworkEntityMappings>()
        .resolve_inbound(PEER, network_entity)
        .unwrap()
        .unwrap();
    {
        let scripts = managed.resource::<ManagedScriptStore>();
        let entry = scripts.get(replica, MANAGED).unwrap();
        assert_eq!(&entry.fixed_fields()[..4], &77i32.to_le_bytes());
        assert_eq!(&entry.fixed_fields()[8..12], &120i32.to_le_bytes());
    }

    let mut target = Fixture::new(false);
    let reverse_transport = bridge();
    let mut reverse_server = EcsIrServerReplication::new();
    let report = reverse_server
        .emit(
            &mut managed,
            &catalog,
            &[PEER],
            &reverse_transport,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert!(report.terminal_failures().is_empty(), "{report:?}");
    let reverse_batch = take_batch(&reverse_transport);
    let reverse_id = managed
        .resource::<NetworkEntityRegistry>()
        .id_for(replica)
        .unwrap();
    let mut reverse_client = EcsIrClientReplication::default();
    reverse_client
        .apply_snapshot(&mut target.world, PEER, &target.catalog, &reverse_batch)
        .unwrap();
    target.activate();
    let replicated = target.read(target.replica(reverse_id));
    assert_eq!(replicated.health, 120);
    assert_eq!(replicated.awake_health, 120);
    assert_eq!(replicated.name, "Acacia");
    assert_eq!(replicated.inventory, [2, 3]);
    assert_eq!(replicated.local_label, "");
}
