use super::*;

pub(super) struct ReferenceFixture {
    pub(super) world: World,
    pub(super) catalog: ScriptReplicationCatalog,
    pub(super) client: EcsIrClientReplication,
    pub(super) peer: ConnectionId,
    pub(super) network_id: NetworkEntityId,
    pub(super) source: ScriptReferenceTable,
    pub(super) source_id: ReferenceId,
    reference_schema: Arc<ReferenceSchema>,
}

impl ReferenceFixture {
    pub(super) fn new() -> Self {
        fn script_entry(type_id: u64) -> FieldBlobEntry {
            FieldBlobEntry {
                type_id,
                layout_fingerprint: 0,
                network_schema_id: 0,
                blob_size: 8,
                blob_alignment: 8,
                fields: vec![FieldEntry {
                    former_names: Vec::new(),
                    type_tag: FIELD_TAG_REFERENCE_RID,
                    replication: ReplicationPolicy::replicated(false, false),
                    ecs_offset: 0,
                    name: "Root".to_owned(),
                }],
                dynamic_fields: Vec::new(),
                default_blob: vec![0; 8],
                dynamic_defaults: Vec::new(),
            }
        }
        let reference = ReferenceTypeEntry {
            full_name: "Game.SharedReference".to_owned(),
            factory_eligible: true,
            field_blob: FieldBlobEntry {
                type_id: REFERENCE_TYPE_ID,
                layout_fingerprint: 0,
                network_schema_id: 0,
                blob_size: 4,
                blob_alignment: 4,
                fields: vec![FieldEntry {
                    former_names: Vec::new(),
                    type_tag: DYNAMIC_TAG_I32,
                    replication: ReplicationPolicy::NONE,
                    ecs_offset: 0,
                    name: "Value".to_owned(),
                }],
                dynamic_fields: Vec::new(),
                default_blob: 5_i32.to_le_bytes().to_vec(),
                dynamic_defaults: Vec::new(),
            },
        };
        let metadata = seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
            script_types: vec![
                script_entry(REFERENCE_SCRIPT_A),
                script_entry(REFERENCE_SCRIPT_B),
            ],
            reference_types: vec![reference],
            reference_contracts: vec![ReferenceContract {
                declared_type: "Game.SharedReference".to_owned(),
                implementers: vec![ReferenceImplementer {
                    full_name: "Game.SharedReference".to_owned(),
                    type_id: REFERENCE_TYPE_ID,
                }],
            }],
            reference_bindings: vec![
                ReferenceBinding {
                    owner_kind: SerializedTypeOwnerKind::Script,
                    owner_type_id: REFERENCE_SCRIPT_A,
                    field_name: "Root".to_owned(),
                    role: ReferenceFieldRole::Fixed,
                    contract_id: ReferenceContractId(0),
                },
                ReferenceBinding {
                    owner_kind: SerializedTypeOwnerKind::Script,
                    owner_type_id: REFERENCE_SCRIPT_B,
                    field_name: "Root".to_owned(),
                    role: ReferenceFieldRole::Fixed,
                    contract_id: ReferenceContractId(0),
                },
            ],
        })
        .unwrap();
        let entries = metadata.script_types.clone();
        let field_map = FieldMapResource::from_metadata(metadata);
        let reference_schema = field_map.reference_schema();
        let mut types = ScriptTypeMap::new();
        for (entry, name) in [
            (&entries[0], "Game.ReferenceA"),
            (&entries[1], "Game.ReferenceB"),
        ] {
            types.register(
                ScriptTypeId(entry.type_id),
                name.to_owned(),
                entry.layout_fingerprint,
                CallbackMask::NONE,
            );
            types.register_field_blob(ScriptTypeId(entry.type_id), 8, 8, 8);
        }
        let catalog = discover_script_replication_catalog(&field_map, &types).unwrap();
        let mut world = World::new();
        world.register_clonable_component::<ComponentDomainMarker>("ComponentDomainMarker");
        PendingScriptFields::register(&mut world);
        ScriptReferenceTable::register(&mut world);
        world.insert_resource(types);
        world.insert_resource(field_map);
        world.insert_resource(ManagedScriptStore::new());
        world.insert_resource(ScriptStorageEpoch::default());
        world.insert_resource(NetworkEntityMappings::new());
        let mut source = ScriptReferenceTable::new(Arc::clone(&reference_schema));
        let source_id = source.create(REFERENCE_TYPE_ID).unwrap();
        Self {
            world,
            catalog,
            client: EcsIrClientReplication::default(),
            peer: ConnectionId(12),
            network_id: NetworkEntityId::new(29).unwrap(),
            source,
            source_id,
            reference_schema,
        }
    }

    pub(super) fn batch(&self, sequence: u64, scripts: &[u64], spawn: bool) -> EcsIrSnapshotBatch {
        let mut snapshots = Vec::with_capacity(scripts.len());
        for script_type_id in scripts {
            let schema = self.catalog.record(*script_type_id).unwrap();
            let fields = vec![
                ScriptFieldRecord::try_new(
                    schema.fields()[0].field_id().get(),
                    schema.fields()[0].storage(),
                    schema.fields()[0].policy(),
                    self.source_id.get().to_le_bytes().to_vec(),
                )
                .unwrap(),
            ];
            let detached = detach_script_reference_fields(
                schema,
                &fields,
                &self.reference_schema,
                &self.source,
                |_| NetworkReferenceId::new(700),
            )
            .unwrap();
            let snapshot = extract_script_snapshot(
                &self.catalog,
                self.network_id,
                *script_type_id,
                Some(&self.source_id.get().to_le_bytes()),
                None,
                Some(detached),
            )
            .unwrap();
            snapshots.push(encode_script_snapshot(&snapshot).unwrap());
        }
        let batch = EcsIrSnapshotBatch::new(
            NonZeroU64::new(sequence).unwrap(),
            Default::default(),
            if spawn {
                vec![self.network_id]
            } else {
                Vec::new()
            },
            Vec::new(),
            Vec::new(),
            snapshots,
        )
        .unwrap();
        self.catalog.encode_network_batch(&batch).unwrap()
    }

    pub(super) fn local_rid(&self, entity: Entity, script_type_id: u64) -> ReferenceId {
        let bytes = managed_fixed_fields(&self.world, entity, script_type_id);
        ReferenceId::new(u64::from_le_bytes(bytes.try_into().unwrap())).unwrap()
    }

    pub(super) fn install_local_reference_entity(&mut self) -> (Entity, ReferenceId) {
        let entity = self.world.spawn();
        self.world.add_component(entity, ComponentDomainMarker(73));
        let mut table = ScriptReferenceTable::new(Arc::clone(&self.reference_schema));
        table.bind_entity(entity).unwrap();
        let local_id = table.create(REFERENCE_TYPE_ID).unwrap();
        self.world.add_component(entity, table);
        insert_managed_script(
            &mut self.world,
            entity,
            REFERENCE_SCRIPT_A,
            local_id.get().to_le_bytes().to_vec(),
            GCHandle(0),
        );
        let mut pending = PendingScriptFields::default();
        pending.insert_existing_native("Game.ReferenceA".to_owned());
        self.world.add_component(entity, pending);
        self.world
            .resource_mut::<NetworkEntityMappings>()
            .insert(
                self.peer,
                self.network_id,
                entity,
                InboundEntityDomain::Components,
            )
            .unwrap();
        (entity, local_id)
    }

    pub(super) fn install_managed_lifecycle(&mut self) -> Entity {
        TEARDOWN_DISPATCHES.with(|count| count.set(0));
        ENTITY_DESTROYED_DISPATCHES.with(|count| count.set(0));
        TEARDOWN_FIRST_STORAGE_EPOCH.with(|epoch| epoch.set(None));
        TEARDOWN_LAST_STORAGE_EPOCH.with(|epoch| epoch.set(None));
        self.world.insert_resource(ScriptDispatcher {
            dispatch_packet: Some(teardown_dispatch()),
        });
        self.world.insert_resource(ScriptStorageEpoch::default());
        self.world
            .insert_resource(ScriptDispatchScope::new(exact_once_dispatch_scope));
        let entity = self
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(self.peer, self.network_id)
            .unwrap();
        let local_id = self.local_rid(entity, REFERENCE_SCRIPT_A);
        self.world
            .get_component_mut::<ScriptReferenceTable>(entity)
            .unwrap()
            .try_install_gc_handle(local_id, GCHandle(0xbeef))
            .unwrap();
        let slot = ScriptSlot::new(
            GCHandle(0xcafe),
            super::entity_bits(entity),
            CallbackMask::NONE,
        );
        self.world
            .resource_mut::<ManagedScriptStore>()
            .adopt_neutralized(entity, ScriptTypeId(REFERENCE_SCRIPT_A), slot, 8)
            .unwrap();
        entity
    }
}
