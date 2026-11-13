use super::*;

pub(super) struct Fixture {
    pub(super) world: World,
    pub(super) catalog: ScriptReplicationCatalog,
    pub(super) client: EcsIrClientReplication,
    pub(super) peer: ConnectionId,
    pub(super) network_id: NetworkEntityId,
}

impl Fixture {
    pub(super) fn new() -> Self {
        Self::new_with_health_field("Health")
    }

    pub(super) fn new_with_health_field(health_field: &str) -> Self {
        let mut entry = FieldBlobEntry {
            type_id: SCRIPT_TYPE_ID,
            layout_fingerprint: 0,
            network_schema_id: 0,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                former_names: Vec::new(),
                type_tag: DYNAMIC_TAG_I32,
                replication: ReplicationPolicy::replicated(true, false),
                ecs_offset: 0,
                name: health_field.to_owned(),
            }],
            dynamic_fields: vec![DynamicFieldEntry {
                former_names: Vec::new(),
                kind: DynamicFieldKind::Scalar,
                replication: ReplicationPolicy::replicated(false, false),
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "Name".to_owned(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            }],
            default_blob: vec![0; 4],
            dynamic_defaults: vec![DynamicFieldDefault {
                name: "Name".to_owned(),
                bytes: string_payload("default"),
            }],
        };
        entry.layout_fingerprint = canonical_script_layout_fingerprint(&entry).unwrap();
        entry.network_schema_id = canonical_network_schema_id(&entry).unwrap();

        let mut types = ScriptTypeMap::new();
        types.register(
            ScriptTypeId(SCRIPT_TYPE_ID),
            "Game.Player".to_owned(),
            entry.layout_fingerprint,
            CallbackMask::NONE,
        );
        types.register_field_blob(ScriptTypeId(SCRIPT_TYPE_ID), 4, 4, 4);
        let field_map = FieldMapResource::from_entries(vec![entry]);
        let catalog = discover_script_replication_catalog(&field_map, &types).unwrap();

        let mut world = World::new();
        PendingScriptFields::register(&mut world);
        ScriptReferenceTable::register(&mut world);
        world.insert_resource(types);
        world.insert_resource(field_map);
        world.insert_resource(ManagedScriptStore::new());
        world.insert_resource(ScriptStorageEpoch::default());
        world.insert_resource(NetworkEntityMappings::new());

        Self {
            world,
            catalog,
            client: EcsIrClientReplication::default(),
            peer: ConnectionId(7),
            network_id: NetworkEntityId::new(9).unwrap(),
        }
    }

    pub(super) fn snapshot_batch(&self, sequence: u64) -> EcsIrSnapshotBatch {
        self.snapshot_batch_with_health(sequence, 120, true)
    }

    pub(super) fn snapshot_batch_with_health(
        &self,
        sequence: u64,
        health: i32,
        spawn: bool,
    ) -> EcsIrSnapshotBatch {
        let schema = self.catalog.record(SCRIPT_TYPE_ID).unwrap();
        let fields = schema
            .fields()
            .iter()
            .map(|field| {
                let bytes = match field.storage() {
                    ScriptFieldStorage::Fixed => health.to_le_bytes().to_vec(),
                    ScriptFieldStorage::Dynamic => string_payload("Acacia"),
                };
                ScriptFieldRecord::try_new(
                    field.field_id().get(),
                    field.storage(),
                    field.policy(),
                    bytes,
                )
                .unwrap()
            })
            .collect();
        let snapshot = ScriptSnapshot::try_new(
            self.network_id,
            SCRIPT_TYPE_ID,
            schema.layout_id().get(),
            schema.network_schema_id().get(),
            fields,
            None,
        )
        .unwrap();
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
            vec![encode_script_snapshot(&snapshot).unwrap()],
        )
        .unwrap();
        self.catalog.encode_network_batch(&batch).unwrap()
    }
}

pub(super) struct RequiredFixture {
    pub(super) world: World,
    pub(super) catalog: ScriptReplicationCatalog,
    pub(super) client: EcsIrClientReplication,
    pub(super) peer: ConnectionId,
    pub(super) network_id: NetworkEntityId,
}

impl RequiredFixture {
    pub(super) fn new() -> Self {
        let mut required = FieldBlobEntry {
            type_id: REQUIRED_SCRIPT_TYPE_ID,
            layout_fingerprint: 0,
            network_schema_id: 0,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                former_names: Vec::new(),
                type_tag: DYNAMIC_TAG_I32,
                replication: ReplicationPolicy::NONE,
                ecs_offset: 0,
                name: "LocalValue".to_owned(),
            }],
            dynamic_fields: vec![DynamicFieldEntry {
                former_names: Vec::new(),
                kind: DynamicFieldKind::Scalar,
                replication: ReplicationPolicy::NONE,
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "LocalName".to_owned(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            }],
            default_blob: 41_i32.to_le_bytes().to_vec(),
            dynamic_defaults: vec![DynamicFieldDefault {
                name: "LocalName".to_owned(),
                bytes: string_payload("required-default"),
            }],
        };
        required.layout_fingerprint = canonical_script_layout_fingerprint(&required).unwrap();
        required.network_schema_id = canonical_network_schema_id(&required).unwrap();
        let mut dependent = FieldBlobEntry {
            type_id: DEPENDENT_SCRIPT_TYPE_ID,
            layout_fingerprint: 0,
            network_schema_id: 0,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                former_names: Vec::new(),
                type_tag: DYNAMIC_TAG_I32,
                replication: ReplicationPolicy::replicated(true, false),
                ecs_offset: 0,
                name: "Health".to_owned(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 4],
            dynamic_defaults: Vec::new(),
        };
        dependent.layout_fingerprint = canonical_script_layout_fingerprint(&dependent).unwrap();
        dependent.network_schema_id = canonical_network_schema_id(&dependent).unwrap();
        let mut local_root = FieldBlobEntry {
            type_id: LOCAL_ROOT_SCRIPT_TYPE_ID,
            layout_fingerprint: 0,
            network_schema_id: 0,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                former_names: Vec::new(),
                type_tag: DYNAMIC_TAG_I32,
                replication: ReplicationPolicy::NONE,
                ecs_offset: 0,
                name: "LocalRootValue".to_owned(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: 17_i32.to_le_bytes().to_vec(),
            dynamic_defaults: Vec::new(),
        };
        local_root.layout_fingerprint = canonical_script_layout_fingerprint(&local_root).unwrap();
        local_root.network_schema_id = canonical_network_schema_id(&local_root).unwrap();

        let mut types = ScriptTypeMap::new();
        types.register(
            ScriptTypeId(REQUIRED_SCRIPT_TYPE_ID),
            "Game.Required".to_owned(),
            required.layout_fingerprint,
            CallbackMask::NONE,
        );
        types.register_field_blob(ScriptTypeId(REQUIRED_SCRIPT_TYPE_ID), 4, 4, 4);
        types.register(
            ScriptTypeId(DEPENDENT_SCRIPT_TYPE_ID),
            "Game.Dependent".to_owned(),
            dependent.layout_fingerprint,
            CallbackMask::NONE,
        );
        types.register_field_blob(ScriptTypeId(DEPENDENT_SCRIPT_TYPE_ID), 4, 4, 4);
        types.register(
            ScriptTypeId(LOCAL_ROOT_SCRIPT_TYPE_ID),
            "Game.LocalRoot".to_owned(),
            local_root.layout_fingerprint,
            CallbackMask::NONE,
        );
        types.register_field_blob(ScriptTypeId(LOCAL_ROOT_SCRIPT_TYPE_ID), 4, 4, 4);
        types.set_required_components(
            ScriptTypeId(DEPENDENT_SCRIPT_TYPE_ID),
            vec![ScriptTypeId(REQUIRED_SCRIPT_TYPE_ID)],
        );
        types.set_required_components(
            ScriptTypeId(LOCAL_ROOT_SCRIPT_TYPE_ID),
            vec![ScriptTypeId(REQUIRED_SCRIPT_TYPE_ID)],
        );
        let field_map = FieldMapResource::from_entries(vec![required, dependent, local_root]);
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
        Self {
            world,
            catalog,
            client: EcsIrClientReplication::default(),
            peer: ConnectionId(8),
            network_id: NetworkEntityId::new(19).unwrap(),
        }
    }

    pub(super) fn dependent_batch(&self, sequence: u64) -> EcsIrSnapshotBatch {
        let schema = self.catalog.record(DEPENDENT_SCRIPT_TYPE_ID).unwrap();
        let fields = vec![
            ScriptFieldRecord::try_new(
                schema.fields()[0].field_id().get(),
                schema.fields()[0].storage(),
                schema.fields()[0].policy(),
                77_i32.to_le_bytes().to_vec(),
            )
            .unwrap(),
        ];
        let snapshot = ScriptSnapshot::try_new(
            self.network_id,
            DEPENDENT_SCRIPT_TYPE_ID,
            schema.layout_id().get(),
            schema.network_schema_id().get(),
            fields,
            None,
        )
        .unwrap();
        let batch = EcsIrSnapshotBatch::new(
            NonZeroU64::new(sequence).unwrap(),
            Default::default(),
            vec![self.network_id],
            Vec::new(),
            Vec::new(),
            vec![encode_script_snapshot(&snapshot).unwrap()],
        )
        .unwrap();
        self.catalog.encode_network_batch(&batch).unwrap()
    }

    pub(super) fn install_local_required_entity(&mut self) -> Entity {
        let entity = self.world.spawn();
        self.world.add_component(entity, ComponentDomainMarker(91));
        insert_managed_script(
            &mut self.world,
            entity,
            REQUIRED_SCRIPT_TYPE_ID,
            303_i32.to_le_bytes().to_vec(),
            GCHandle(0),
        );
        let mut pending = PendingScriptFields::default();
        pending.insert_existing_native("Game.Required".to_owned());
        self.world.add_component(entity, pending);
        let mut dynamic = DynamicScriptFields::default();
        dynamic.set(
            REQUIRED_SCRIPT_TYPE_ID,
            "LocalName".to_owned(),
            DynamicFieldValue::binary(string_payload("local-value")),
        );
        *self
            .world
            .resource_mut::<ManagedScriptStore>()
            .dynamic_fields_mut(entity)
            .unwrap() = dynamic;
        self.world
            .resource_mut::<NetworkEntityMappings>()
            .insert(
                self.peer,
                self.network_id,
                entity,
                InboundEntityDomain::Components,
            )
            .unwrap();
        entity
    }

    pub(super) fn attach_local_root(&mut self, entity: Entity) {
        insert_managed_script(
            &mut self.world,
            entity,
            LOCAL_ROOT_SCRIPT_TYPE_ID,
            808_i32.to_le_bytes().to_vec(),
            GCHandle(0),
        );
        let mut pending = self
            .world
            .get_component::<PendingScriptFields>(entity)
            .map(|pending| pending.clone())
            .unwrap_or_default();
        pending.insert_existing_native("Game.LocalRoot".to_owned());
        self.world.add_component(entity, pending);
    }

    pub(super) fn attach_local_dependent(&mut self, entity: Entity) {
        insert_managed_script(
            &mut self.world,
            entity,
            DEPENDENT_SCRIPT_TYPE_ID,
            909_i32.to_le_bytes().to_vec(),
            GCHandle(0),
        );
        let mut pending = self
            .world
            .get_component::<PendingScriptFields>(entity)
            .map(|pending| pending.clone())
            .unwrap_or_default();
        pending.insert_existing_native("Game.Dependent".to_owned());
        self.world.add_component(entity, pending);
    }
}
