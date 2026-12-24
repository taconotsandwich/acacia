use super::*;
use crate::ffi::script::fields::register_field_blob_layout;

pub(crate) struct Fixture {
    pub(crate) world: World,
    pub(crate) entity: Entity,
    pub(crate) owner_a: OwnerKey,
    pub(crate) owner_b: Option<OwnerKey>,
}

impl Fixture {
    pub(crate) fn new(two_scripts: bool) -> Self {
        let type_ids = if two_scripts {
            vec![TYPE_A, TYPE_B]
        } else {
            vec![TYPE_A]
        };
        Self::from_metadata(two_scripts, field_map_metadata(&type_ids, false))
    }

    pub(crate) fn new_with_dynamic_rid_list() -> Self {
        Self::from_metadata(false, field_map_metadata(&[TYPE_A], true))
    }

    fn from_metadata(two_scripts: bool, metadata: FieldMapMetadata) -> Self {
        let layout_fingerprint = |type_id| {
            metadata
                .script_types
                .iter()
                .find(|entry| entry.type_id == type_id)
                .expect("packet fixture layout")
                .layout_fingerprint
        };
        let mut world = World::new();
        ScriptReferenceTable::register(&mut world);

        let mut types = ScriptTypeMap::new();
        types.register(
            ScriptTypeId::from_raw_unchecked(TYPE_A),
            "Packet.TestA".to_owned(),
            layout_fingerprint(TYPE_A),
            CallbackMask::NONE,
        );
        if two_scripts {
            types.register(
                ScriptTypeId::from_raw_unchecked(TYPE_B),
                "Packet.TestB".to_owned(),
                layout_fingerprint(TYPE_B),
                CallbackMask::NONE,
            );
        }
        world.insert_resource(types);
        assert_eq!(
            register_field_blob_layout(&mut world, ScriptTypeId::from_raw_unchecked(TYPE_A), 8, 8),
            StatusCode::Ok
        );
        if two_scripts {
            assert_eq!(
                register_field_blob_layout(&mut world, ScriptTypeId::from_raw_unchecked(TYPE_B), 8, 8),
                StatusCode::Ok
            );
        }
        let fields = FieldMapResource::from_metadata(metadata);
        let layout_a = fields.script_packet_layout_id(TYPE_A).unwrap();
        let layout_b = two_scripts.then(|| fields.script_packet_layout_id(TYPE_B).unwrap());
        world.insert_resource(fields);
        world.insert_resource(ScriptStorageEpoch::default());
        world.insert_resource(ActiveManagedDispatchSerial::new(DISPATCH_SERIAL).unwrap());
        world.insert_resource(ManagedScriptStore::new());
        world.insert_resource(ScriptMutationJournal::default());

        let entity = world.spawn();
        let entity_bits = FfiEntity::from(entity).0;
        world
            .resource_mut::<ManagedScriptStore>()
            .insert(
                entity,
                ScriptTypeId::from_raw_unchecked(TYPE_A),
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(1), entity_bits, CallbackMask::NONE),
                    vec![0; 8],
                ),
                8,
            )
            .unwrap();
        acacia_scripting_core::managed_component::attach(
            &mut world,
            entity,
            ScriptTypeId::from_raw_unchecked(TYPE_A),
            true,
        );
        if two_scripts {
            world
                .resource_mut::<ManagedScriptStore>()
                .insert(
                    entity,
                    ScriptTypeId::from_raw_unchecked(TYPE_B),
                    ManagedScriptEntry::new(
                        ScriptSlot::new(GCHandle(2), entity_bits, CallbackMask::NONE),
                        vec![0; 8],
                    ),
                    8,
                )
                .unwrap();
            acacia_scripting_core::managed_component::attach(
                &mut world,
                entity,
                ScriptTypeId::from_raw_unchecked(TYPE_B),
                true,
            );
        }
        let attachment_a = world
            .resource::<ManagedScriptStore>()
            .get(entity, ScriptTypeId::from_raw_unchecked(TYPE_A))
            .unwrap()
            .attachment_identity();
        let attachment_b = two_scripts.then(|| {
            world
                .resource::<ManagedScriptStore>()
                .get(entity, ScriptTypeId::from_raw_unchecked(TYPE_B))
                .unwrap()
                .attachment_identity()
        });
        Self {
            world,
            entity,
            owner_a: OwnerKey::script(entity_bits, TYPE_A, layout_a, attachment_a).unwrap(),
            owner_b: layout_b
                .zip(attachment_b)
                .map(|(layout, attachment)| OwnerKey::script(entity_bits, TYPE_B, layout, attachment).unwrap()),
        }
    }

    pub(crate) fn add_script_a_entity(&mut self) -> OwnerKey {
        let entity = self.world.spawn();
        let entity_bits = FfiEntity::from(entity).0;
        self.world
            .resource_mut::<ManagedScriptStore>()
            .insert(
                entity,
                ScriptTypeId::from_raw_unchecked(TYPE_A),
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(3), entity_bits, CallbackMask::NONE),
                    vec![0; 8],
                ),
                8,
            )
            .unwrap();
        acacia_scripting_core::managed_component::attach(
            &mut self.world,
            entity,
            ScriptTypeId::from_raw_unchecked(TYPE_A),
            true,
        );
        OwnerKey::script(
            entity_bits,
            TYPE_A,
            self.world
                .resource::<FieldMapResource>()
                .script_packet_layout_id(TYPE_A)
                .unwrap(),
            self.world
                .resource::<ManagedScriptStore>()
                .get(entity, ScriptTypeId::from_raw_unchecked(TYPE_A))
                .unwrap()
                .attachment_identity(),
        )
        .unwrap()
    }

    pub(crate) fn fixed_a(&self) -> Vec<u8> {
        self.world
            .resource::<ManagedScriptStore>()
            .get(self.entity, ScriptTypeId::from_raw_unchecked(TYPE_A))
            .unwrap()
            .fixed_fields()
            .to_vec()
    }

    pub(crate) fn set_fixed_a(&mut self, bytes: &[u8]) {
        assert_eq!(bytes.len(), 8);
        self.world
            .resource_mut::<ManagedScriptStore>()
            .fixed_fields_mut(self.entity, ScriptTypeId::from_raw_unchecked(TYPE_A))
            .unwrap()
            .copy_from_slice(bytes);
    }

    pub(crate) fn dynamic_a(&self) -> Option<Vec<u8>> {
        self.world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(self.entity)
            .and_then(|fields| fields.get(TYPE_A, "DynamicTarget"))
            .map(|value| value.bytes.clone())
    }

    pub(crate) fn label_a(&self) -> Option<Vec<u8>> {
        self.dynamic_field_a("Label")
    }

    pub(crate) fn dynamic_targets_a(&self) -> Option<Vec<u8>> {
        self.dynamic_field_a("DynamicTargets")
    }

    fn dynamic_field_a(&self, name: &str) -> Option<Vec<u8>> {
        self.world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(self.entity)
            .and_then(|fields| fields.get(TYPE_A, name))
            .map(|value| value.bytes.clone())
    }

    pub(crate) fn insert_reference(&mut self) -> OwnerKey {
        if self.world.get_component::<ScriptReferenceTable>(self.entity).is_none() {
            let schema = self.world.resource::<FieldMapResource>().reference_schema();
            let mut table = ScriptReferenceTable::new(schema);
            table.bind_entity(self.entity).unwrap();
            self.world.add_component(self.entity, table);
        }
        let mut table = self
            .world
            .get_component_mut::<ScriptReferenceTable>(self.entity)
            .unwrap();
        let reference_id = table
            .insert(REFERENCE_TYPE, ReferencePayload::new(vec![0; 16], BTreeMap::new()))
            .unwrap();
        let entry = table.get(reference_id).unwrap();
        OwnerKey::reference(
            FfiEntity::from(self.entity).0,
            entry.concrete_type_id(),
            entry.layout_id().value(),
            table.owner().value(),
            reference_id.value(),
        )
        .unwrap()
    }
}

pub(crate) fn install_reference_handle(fixture: &mut Fixture) -> ReferenceId {
    let owner = fixture.insert_reference();
    let reference_id = ReferenceId::new(owner.reference_id).unwrap();
    fixture
        .world
        .get_component_mut::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .try_install_gc_handle(reference_id, GCHandle(0xfeed))
        .unwrap();
    reference_id
}

pub(crate) fn install_retirement_capture(fixture: &mut Fixture) -> ReferenceId {
    let reference_id = install_reference_handle(fixture);
    fixture.world.remove_resource::<ActiveManagedDispatchSerial>();
    fixture.world.insert_resource(ScriptDispatcher {
        dispatch_packet: Some(capture_retirement_dispatch),
    });
    fixture.world.insert_resource(ManagedDispatchState::default());
    RETIREMENT_DISPATCH_EPOCH.with(|epoch| epoch.set(0));
    reference_id
}

pub(crate) fn assert_retirement_epoch_advanced(fixture: &Fixture, before: u64) {
    let after = fixture.world.resource::<ScriptStorageEpoch>().get();
    assert!(after > before);
    RETIREMENT_DISPATCH_EPOCH.with(|epoch| assert_eq!(epoch.get(), after));
}

pub(crate) fn drain_mutations(world: &mut World) -> ScriptMutationBatch {
    world.resource_mut::<ScriptMutationJournal>().drain()
}
