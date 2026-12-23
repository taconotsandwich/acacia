use super::*;
use crate::authority::NetworkOwner;
use crate::prediction::InputSeq;
use crate::replication::ScriptInputProgress;
use crate::replication::input_progress::AcceptedInput;
use crate::replication::script::ScriptSnapshot;
use acacia_script_fields::DynamicFieldValue;
use acacia_script_fields::field_map::{
    DYNAMIC_TAG_STRING, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole,
    FIELD_TAG_REFERENCE_RID, FieldMapMetadata, ReferenceBinding, ReferenceContract, ReferenceContractId,
    ReferenceFieldRole, ReferenceImplementer, ReferenceTypeEntry, SerializedTypeOwnerKind,
    reflection::seal_field_map_metadata_layout_fingerprints,
};

const REFERENCE_TYPE_ID: u64 = 0x60a1;
const UNIT_BYTES: usize = 16;

/// The fields of `Game.Unit` by their number in its schema.
const HEALTH: u32 = 1;
const ARMOR: u32 = 2;
const TARGET: u32 = 3;
const NAME: u32 = 4;
const SLOTS: u32 = 5;
const EVERY_FIELD: [u32; 5] = [HEALTH, ARMOR, TARGET, NAME, SLOTS];

const FIRST: ConnectionId = ConnectionId(7);
const SECOND: ConnectionId = ConnectionId(8);
const BOTH: [ConnectionId; 2] = [FIRST, SECOND];

fn fixed_field(name: &str, type_tag: u8, ecs_offset: u16) -> FieldEntry {
    FieldEntry {
        former_names: Vec::new(),
        type_tag,
        replication: ReplicationPolicy::replicated(false, false),
        ecs_offset,
        name: name.to_owned(),
    }
}

fn dynamic_field(name: &str, kind: DynamicFieldKind, key_tag: u8, value_tag: u8) -> DynamicFieldEntry {
    DynamicFieldEntry {
        former_names: Vec::new(),
        kind,
        replication: ReplicationPolicy::replicated(false, false),
        element_tag: 0,
        key_tag,
        value_tag,
        name: name.to_owned(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    }
}

fn string_payload(value: &str) -> Vec<u8> {
    [&(value.len() as i32).to_le_bytes(), value.as_bytes()].concat()
}

/// `Game.Unit`: two numbers, a `Game.Weapon`, a string and the weapons by slot.
fn unit_metadata() -> FieldMapMetadata {
    let unit = FieldBlobEntry {
        type_id: SCRIPT_TYPE_ID,
        layout_fingerprint: 0,
        network_schema_id: 0,
        blob_size: UNIT_BYTES as u32,
        blob_alignment: 8,
        fields: vec![
            fixed_field("Health", DYNAMIC_TAG_I32, 0),
            fixed_field("Armor", DYNAMIC_TAG_I32, 4),
            fixed_field("Target", FIELD_TAG_REFERENCE_RID, 8),
        ],
        dynamic_fields: vec![
            dynamic_field("Name", DynamicFieldKind::Scalar, 0, DYNAMIC_TAG_STRING),
            dynamic_field(
                "Slots",
                DynamicFieldKind::Dictionary,
                DYNAMIC_TAG_I32,
                FIELD_TAG_REFERENCE_RID,
            ),
        ],
        default_blob: vec![0; UNIT_BYTES],
        dynamic_defaults: vec![
            DynamicFieldDefault {
                name: "Name".to_owned(),
                bytes: string_payload(""),
            },
            DynamicFieldDefault {
                name: "Slots".to_owned(),
                bytes: 0i32.to_le_bytes().to_vec(),
            },
        ],
    };
    let weapon = ReferenceTypeEntry {
        full_name: "Game.Weapon".to_owned(),
        factory_eligible: true,
        field_blob: FieldBlobEntry {
            type_id: REFERENCE_TYPE_ID,
            layout_fingerprint: 0,
            network_schema_id: 0,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                replication: ReplicationPolicy::NONE,
                ..fixed_field("Damage", DYNAMIC_TAG_I32, 0)
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 4],
            dynamic_defaults: Vec::new(),
        },
    };
    let slot_weapon = ReferenceFieldRole::Dynamic {
        role: DynamicReferenceRole::Value,
        aggregate_path: None,
    };
    let binding = |field_name: &str, role| ReferenceBinding {
        owner_kind: SerializedTypeOwnerKind::Script,
        owner_type_id: SCRIPT_TYPE_ID,
        field_name: field_name.to_owned(),
        role,
        contract_id: ReferenceContractId(0),
    };
    seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
        script_types: vec![unit],
        reference_types: vec![weapon],
        reference_contracts: vec![ReferenceContract {
            declared_type: "Game.Weapon".to_owned(),
            implementers: vec![ReferenceImplementer {
                full_name: "Game.Weapon".to_owned(),
                type_id: REFERENCE_TYPE_ID,
            }],
        }],
        reference_bindings: vec![
            binding("Target", ReferenceFieldRole::Fixed),
            binding("Slots", slot_weapon),
        ],
    })
    .unwrap()
}

/// A server of one `Game.Unit` with the clients [`BOTH`].
struct Served {
    fixture: Fixture,
    server: EcsIrServerReplication,
    bridge: ReplicationBridgeSession,
    weapons: [ReferenceId; 2],
    /// Whether the last emit reached every client.
    covered: bool,
}

type Sent = Vec<(ConnectionId, EcsIrSnapshotBatch)>;

impl Served {
    fn new() -> Self {
        let script_type = ScriptTypeId::from_raw_unchecked(SCRIPT_TYPE_ID);
        let metadata = unit_metadata();
        let layout_id = metadata.script_types[0].layout_fingerprint;
        let field_map = FieldMapResource::from_metadata(metadata);
        let mut types = ScriptTypeMap::new();
        types.register(script_type, "Game.Unit".to_owned(), layout_id, CallbackMask::NONE);
        types.register_field_blob(script_type, UNIT_BYTES, 8, UNIT_BYTES);
        let catalog = discover_script_replication_catalog(&field_map, &types).unwrap();

        let mut world = World::new();
        world.register_component::<NetworkOwner>("NetworkOwner");
        ScriptReferenceTable::register(&mut world);
        let entity = world.spawn();
        let mut table = ScriptReferenceTable::new(field_map.reference_schema());
        table.bind_entity(entity).unwrap();
        let weapons = [(); 2].map(|()| table.create(REFERENCE_TYPE_ID).unwrap());
        world.add_component(entity, table);
        world.insert_resource(types);
        world.insert_resource(field_map);
        world.insert_resource(ManagedScriptStore::new());
        world.insert_resource(NetworkEntityRegistry::new());
        let mut served = Self {
            fixture: Fixture {
                world,
                catalog,
                entity,
                entities: vec![entity],
                layout_id,
            },
            server: EcsIrServerReplication::new(),
            bridge: bridge_with(&BOTH),
            weapons,
            covered: false,
        };
        served.attach(vec![0; UNIT_BYTES]);
        served.write(HEALTH, 120i32.to_le_bytes());
        served.write(ARMOR, 5i32.to_le_bytes());
        served.write(TARGET, weapons[0].value().to_le_bytes());
        served
    }

    fn attach(&mut self, fixed: Vec<u8>) {
        let entity = self.fixture.entity;
        let script_type = ScriptTypeId::from_raw_unchecked(SCRIPT_TYPE_ID);
        let slot = ScriptSlot::new(GCHandle(9), entity_bits(entity), CallbackMask::NONE);
        self.fixture
            .world
            .resource_mut::<ManagedScriptStore>()
            .insert(entity, script_type, ManagedScriptEntry::new(slot, fixed), UNIT_BYTES)
            .unwrap();
        acacia_scripting_core::managed_component::attach(&mut self.fixture.world, entity, script_type, true);
        self.rename("Ash");
        self.equip(1, self.weapons[1]);
    }

    fn write<const N: usize>(&mut self, field: u32, value: [u8; N]) {
        let offset = [0, 4, 8][field as usize - 1];
        self.fixture
            .world
            .resource_mut::<ManagedScriptStore>()
            .fixed_fields_mut(self.fixture.entity, ScriptTypeId::from_raw_unchecked(SCRIPT_TYPE_ID))
            .unwrap()[offset..offset + N]
            .copy_from_slice(&value);
    }

    fn write_dynamic(&mut self, name: &str, payload: Vec<u8>) {
        self.fixture
            .world
            .resource_mut::<ManagedScriptStore>()
            .dynamic_fields_mut(self.fixture.entity)
            .unwrap()
            .set(SCRIPT_TYPE_ID, name.to_owned(), DynamicFieldValue::binary(payload));
    }

    fn rename(&mut self, name: &str) {
        self.write_dynamic("Name", string_payload(name));
    }

    /// Leaves `weapon` alone in `slot`.
    fn equip(&mut self, slot: i32, weapon: ReferenceId) {
        let payload = [
            &1i32.to_le_bytes()[..],
            &slot.to_le_bytes(),
            &weapon.value().to_le_bytes(),
        ]
        .concat();
        self.write_dynamic("Slots", payload);
    }

    /// Leaves no room for a batch to `peer` until the next emit is over.
    fn block(&self, peer: ConnectionId) {
        for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
            self.bridge.enqueue_outbound(peer, vec![0]).unwrap();
        }
    }

    /// The number of the last input the server took from [`FIRST`].
    fn accept_input(&mut self, sequence: u32) {
        let entity = self.fixture.entity;
        let world = &mut self.fixture.world;
        let id = world.resource::<NetworkEntityRegistry>().id_for(entity).unwrap();
        let input = AcceptedInput {
            entity,
            attachment: crate::rpc::dispatch::attachment_identity(world, entity, SCRIPT_TYPE_ID).unwrap(),
            generation: self.bridge.status().generation,
            owner: FIRST,
            sequence: InputSeq(sequence),
        };
        let mut progress = ScriptInputProgress::default();
        let key = EcsIrScriptKey::new(id, SCRIPT_TYPE_ID).unwrap();
        progress.server.insert(key, input);
        world.insert_resource(progress);
    }

    fn emit(&mut self, ready: &[ConnectionId]) -> Sent {
        self.emit_after(ready, false)
    }

    /// What an emit sends once the script was reported as written.
    fn emit_after(&mut self, ready: &[ConnectionId], full_resync_required: bool) -> Sent {
        let mutations = ScriptMutationBatch {
            full_resync_required,
            owner_resyncs: vec![script_owner(&self.fixture, self.fixture.entity)],
            fields: Vec::new(),
        };
        self.emit_with(ready, &mutations)
    }

    fn emit_with(&mut self, ready: &[ConnectionId], mutations: &ScriptMutationBatch) -> Sent {
        let Fixture { world, catalog, .. } = &mut self.fixture;
        let report = self
            .server
            .emit(world, catalog, ready, &self.bridge, mutations)
            .unwrap();
        self.covered = report.journal_covered();
        let mut sent = drain_snapshot_batches(&self.bridge);
        sent.sort_by_key(|(peer, _)| peer.0);
        sent
    }

    fn script(&self, batch: &EcsIrSnapshotBatch) -> ScriptSnapshot {
        assert_eq!(batch.scripts().len(), 1);
        decode_script_snapshot(&self.fixture.catalog, &batch.scripts()[0]).unwrap()
    }

    /// The fields that each client was sent.
    fn held(&self, sent: &Sent) -> Vec<(ConnectionId, Vec<u32>)> {
        sent.iter()
            .map(|(peer, batch)| {
                let script = self.script(batch);
                (
                    *peer,
                    script.fields().iter().map(|field| field.field_id().get()).collect(),
                )
            })
            .collect()
    }
}

fn values(script: &ScriptSnapshot) -> Vec<(u32, &[u8])> {
    script
        .fields()
        .iter()
        .map(|field| (field.field_id().get(), field.bytes()))
        .collect()
}

#[test]
fn a_changed_field_is_sent_alone() {
    let mut served = Served::new();
    let sent = served.emit(&[FIRST]);
    assert_eq!(served.held(&sent), [(FIRST, EVERY_FIELD.to_vec())]);

    served.write(ARMOR, 6i32.to_le_bytes());
    let sent = served.emit(&[FIRST]);
    let script = served.script(&sent[0].1);
    assert_eq!(values(&script), [(ARMOR, &6i32.to_le_bytes()[..])]);
    assert_eq!(script.reference_attachment(), None);

    served.rename("Birch");
    let sent = served.emit(&[FIRST]);
    assert_eq!(
        values(&served.script(&sent[0].1)),
        [(NAME, &string_payload("Birch")[..])]
    );
    assert!(served.emit(&[FIRST]).is_empty());
}

#[test]
fn changes_made_around_a_blocked_send_arrive_together() {
    let mut served = Served::new();
    served.emit(&BOTH);
    let before = served.server.peers[&FIRST].scripts.clone();

    served.write(HEALTH, 121i32.to_le_bytes());
    served.block(FIRST);
    let sent = served.emit(&BOTH);
    assert!(!served.covered);
    assert_eq!(served.held(&sent), [(SECOND, vec![HEALTH])]);
    assert_eq!(served.server.peers[&FIRST].scripts, before);

    served.write(ARMOR, 6i32.to_le_bytes());
    let sent = served.emit(&BOTH);
    assert!(served.covered);
    assert_eq!(
        served.held(&sent),
        [(FIRST, vec![HEALTH, ARMOR]), (SECOND, vec![ARMOR])]
    );
    assert_eq!(
        values(&served.script(&sent[0].1)),
        [(HEALTH, &121i32.to_le_bytes()[..]), (ARMOR, &6i32.to_le_bytes()[..])]
    );
    assert!(served.emit(&BOTH).is_empty());
}

#[test]
fn a_late_joiner_gets_every_field_and_the_others_only_the_change() {
    let mut served = Served::new();
    served.emit(&[FIRST]);
    served.write(HEALTH, 121i32.to_le_bytes());
    let sent = served.emit(&BOTH);
    assert_eq!(
        served.held(&sent),
        [(FIRST, vec![HEALTH]), (SECOND, EVERY_FIELD.to_vec())]
    );
    let joined = served.script(&sent[1].1);
    assert_eq!(values(&joined)[0], (HEALTH, &121i32.to_le_bytes()[..]));
    assert_eq!(served.server.last_emit_work.snapshot_materializations, 1);

    served.write(ARMOR, 6i32.to_le_bytes());
    let sent = served.emit(&BOTH);
    assert_eq!(served.held(&sent), [(FIRST, vec![ARMOR]), (SECOND, vec![ARMOR])]);
}

#[test]
fn a_full_resync_sends_every_field_of_a_changed_script() {
    let mut served = Served::new();
    served.emit(&[FIRST]);
    served.write(HEALTH, 121i32.to_le_bytes());
    let sent = served.emit_after(&[FIRST], true);
    assert_eq!(served.held(&sent), [(FIRST, EVERY_FIELD.to_vec())]);

    served.write(HEALTH, 122i32.to_le_bytes());
    let sent = served.emit(&[FIRST]);
    assert_eq!(served.held(&sent), [(FIRST, vec![HEALTH])]);
}

#[test]
fn an_owner_gets_every_field_while_its_input_is_acknowledged_and_once_after() {
    let mut served = Served::new();
    let entity = served.fixture.entity;
    served.fixture.world.add_component(entity, NetworkOwner(FIRST));
    served.emit(&BOTH);
    let acknowledged = |sent: &Sent| {
        sent.iter()
            .map(|(_, batch)| batch.input_acks().iter().map(|ack| ack.sequence().0).collect())
            .collect::<Vec<Vec<u32>>>()
    };

    served.accept_input(1);
    let sent = served.emit(&BOTH);
    assert_eq!(served.held(&sent), [(FIRST, EVERY_FIELD.to_vec())]);
    assert_eq!(acknowledged(&sent), [[1]]);
    assert!(served.emit(&BOTH).is_empty());

    served.write(HEALTH, 121i32.to_le_bytes());
    let sent = served.emit(&BOTH);
    assert_eq!(
        served.held(&sent),
        [(FIRST, EVERY_FIELD.to_vec()), (SECOND, vec![HEALTH])]
    );
    assert_eq!(acknowledged(&sent), [vec![1], vec![]]);

    served.fixture.world.resource_mut::<ScriptInputProgress>().clear();
    let sent = served.emit(&BOTH);
    assert_eq!(served.held(&sent), [(FIRST, EVERY_FIELD.to_vec())]);
    assert_eq!(acknowledged(&sent), [Vec::<u32>::new()]);

    served.write(ARMOR, 6i32.to_le_bytes());
    let sent = served.emit(&BOTH);
    assert_eq!(served.held(&sent), [(FIRST, vec![ARMOR]), (SECOND, vec![ARMOR])]);
}

#[test]
fn a_script_is_read_until_its_last_acknowledgement_is_followed_by_none() {
    let mut served = Served::new();
    let entity = served.fixture.entity;
    let quiet = ScriptMutationBatch::default();
    served.fixture.world.add_component(entity, NetworkOwner(FIRST));
    served.emit(&BOTH);
    served.accept_input(1);
    served.emit_with(&BOTH, &quiet);
    let acknowledging = |served: &Served| BOTH.map(|peer| served.server.peers[&peer].acknowledging.len());
    assert_eq!(acknowledging(&served), [1, 0]);

    served.fixture.world.resource_mut::<ScriptInputProgress>().clear();
    let sent = served.emit_with(&BOTH, &quiet);
    assert_eq!(served.held(&sent), [(FIRST, EVERY_FIELD.to_vec())]);
    assert_eq!(acknowledging(&served), [0, 0]);
    assert!(served.emit_with(&BOTH, &quiet).is_empty());
    assert_eq!(served.server.last_emit_work.fast_path_peers, 2);

    served.accept_input(2);
    served.emit_with(&BOTH, &quiet);
    assert_eq!(acknowledging(&served), [1, 0]);
    served
        .fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .remove(entity, ScriptTypeId::from_raw_unchecked(SCRIPT_TYPE_ID))
        .unwrap();
    served.emit_with(&BOTH, &quiet);
    assert_eq!(acknowledging(&served), [0, 0]);
}

#[test]
fn a_change_to_any_reference_sends_every_reference_field_and_their_attachment() {
    let mut served = Served::new();
    let [_, bow] = served.weapons;
    let entity = served.fixture.entity;
    served.emit(&[FIRST]);

    served
        .fixture
        .world
        .get_component_mut::<ScriptReferenceTable>(entity)
        .unwrap()
        .replace_fixed(bow, 40i32.to_le_bytes().to_vec())
        .unwrap();
    let sent = served.emit(&[FIRST]);
    assert_eq!(served.held(&sent), [(FIRST, vec![TARGET, SLOTS])]);
    let before = served.script(&sent[0].1);
    assert!(before.reference_attachment().is_some());

    served.equip(2, bow);
    let sent = served.emit(&[FIRST]);
    assert_eq!(served.held(&sent), [(FIRST, vec![TARGET, SLOTS])]);
    let after = served.script(&sent[0].1);
    assert_eq!(after.reference_attachment(), before.reference_attachment());

    served.write(TARGET, 0u64.to_le_bytes());
    let sent = served.emit(&[FIRST]);
    assert_eq!(served.held(&sent), [(FIRST, vec![TARGET, SLOTS])]);
    assert!(served.emit(&[FIRST]).is_empty());
}

#[test]
fn a_script_attached_again_starts_from_every_field() {
    let mut served = Served::new();
    served.emit(&[FIRST]);
    let entity = served.fixture.entity;
    let script_type = ScriptTypeId::from_raw_unchecked(SCRIPT_TYPE_ID);
    let removed = served
        .fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .remove(entity, script_type)
        .unwrap();
    let fixed = removed.fixed_fields().to_vec();
    served.attach(fixed);
    let mut sent = served.emit(&[FIRST]);
    let (_, removal) = sent.remove(0);
    assert!(removal.scripts().is_empty());
    assert_eq!(removal.removed_scripts().len(), 1);
    assert!(sent[0].1.spawns().is_empty());
    assert_eq!(served.held(&sent), [(FIRST, EVERY_FIELD.to_vec())]);
    assert!(served.emit(&[FIRST]).is_empty());

    served.write(HEALTH, 121i32.to_le_bytes());
    let sent = served.emit(&[FIRST]);
    assert_eq!(served.held(&sent), [(FIRST, vec![HEALTH])]);
}

#[test]
fn scripts_are_kept_while_they_exist_and_a_client_reads_them() {
    let mut fixture = fixture_with_count(2);
    let bridge = bridge_with(&BOTH);
    let mut server = EcsIrServerReplication::new();
    let kept = |server: &mut EcsIrServerReplication, fixture: &mut Fixture, ready: &[ConnectionId]| {
        let mutations = ScriptMutationBatch::default();
        server
            .emit(&mut fixture.world, &fixture.catalog, ready, &bridge, &mutations)
            .unwrap();
        drain_snapshot_batches(&bridge);
        server.snapshots.scripts.len()
    };
    assert_eq!(kept(&mut server, &mut fixture, &BOTH), 2);
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .remove(fixture.entities[1], ScriptTypeId::from_raw_unchecked(SCRIPT_TYPE_ID))
        .unwrap();
    assert_eq!(kept(&mut server, &mut fixture, &BOTH), 1);
    assert_eq!(kept(&mut server, &mut fixture, &[SECOND]), 1);
    assert_eq!(kept(&mut server, &mut fixture, &[]), 0);
    assert_eq!(kept(&mut server, &mut fixture, &[FIRST]), 1);
    server.reset();
    assert!(server.snapshots.scripts.is_empty());
}

#[test]
fn an_emit_without_a_number_left_is_refused() {
    let mut fixture = fixture();
    let bridge = bridge_with(&[FIRST]);
    let mut server = EcsIrServerReplication::new();
    server.snapshots.revision = u64::MAX;
    let mutations = ScriptMutationBatch::default();
    let refused = server.emit(&mut fixture.world, &fixture.catalog, &[FIRST], &bridge, &mutations);
    assert!(matches!(refused, Err(EcsIrServerError::CounterOverflow)));
    assert_eq!(bridge.next_outbound_len().unwrap(), None);
}
