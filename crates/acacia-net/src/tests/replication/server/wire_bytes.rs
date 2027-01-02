//! The exact bytes that a server sends two clients over a mix of changes.

use acacia_core::engine::EntityBits;
use std::fmt::Write as _;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_script_fields::field_map::{
    DYNAMIC_TAG_I32, DYNAMIC_TAG_STRING, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry,
    FieldEntry, FieldMapResource, ReplicationPolicy, reflection::canonical_network_schema_id,
    reflection::canonical_script_layout_fingerprint,
};
use acacia_script_fields::{DynamicFieldValue, GCHandle};
use acacia_scripting_core::script_packet::wire::OwnerKey;
use acacia_scripting_core::{
    CallbackMask, ManagedScriptEntry, ManagedScriptStore, ScriptMutationBatch, ScriptSlot, ScriptTypeId, ScriptTypeMap,
    managed_component,
};

use super::{ServerReplication, ServerReplicationError};
use crate::authority::NetworkOwner;
use crate::core::net::{ConnectionId, SessionRole};
use crate::prediction::InputSeq;
use crate::replication::ScriptInputProgress;
use crate::replication::bridge::ReplicationBridgeSession;
use crate::replication::entity::NetworkEntityRegistry;
use crate::replication::input_progress::AcceptedInput;
use crate::replication::script::{
    ScriptReplicationCatalog, ScriptReplicationError, discover_script_replication_catalog,
};
use crate::replication::wire::NetworkScriptKey;

const UNIT: u64 = 0x31;
const SCORE: u64 = 0x32;
const FIRST: ConnectionId = ConnectionId(7);
const SECOND: ConnectionId = ConnectionId(8);

fn string_payload(value: &str) -> Vec<u8> {
    [&(value.len() as i32).to_le_bytes(), value.as_bytes()].concat()
}

/// A script with the `numbers` and, when `named`, a string.
fn script_type(type_id: u64, numbers: &[&str], named: bool) -> FieldBlobEntry {
    let replication = ReplicationPolicy::replicated(false, false);
    let blob_size = 4 * numbers.len();
    let mut entry = FieldBlobEntry {
        type_id,
        layout_fingerprint: 0,
        network_schema_id: 0,
        blob_size: blob_size as u32,
        blob_alignment: 4,
        fields: numbers
            .iter()
            .enumerate()
            .map(|(index, name)| FieldEntry {
                former_names: Vec::new(),
                type_tag: DYNAMIC_TAG_I32,
                replication,
                ecs_offset: 4 * index as u16,
                name: (*name).to_owned(),
            })
            .collect(),
        dynamic_fields: Vec::new(),
        default_blob: vec![0; blob_size],
        dynamic_defaults: Vec::new(),
    };
    if named {
        entry.dynamic_fields.push(DynamicFieldEntry {
            former_names: Vec::new(),
            kind: DynamicFieldKind::Scalar,
            replication,
            element_tag: 0,
            key_tag: 0,
            value_tag: DYNAMIC_TAG_STRING,
            name: "Name".to_owned(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        });
        entry.dynamic_defaults.push(DynamicFieldDefault {
            name: "Name".to_owned(),
            bytes: string_payload(""),
        });
    }
    entry.layout_fingerprint = canonical_script_layout_fingerprint(&entry).unwrap();
    entry.network_schema_id = canonical_network_schema_id(&entry).unwrap();
    entry
}

struct Served {
    world: World,
    catalog: ScriptReplicationCatalog,
    server: ServerReplication,
    bridge: ReplicationBridgeSession,
    written: Vec<OwnerKey>,
}

impl Served {
    fn new() -> Self {
        let entries = vec![
            script_type(UNIT, &["Health", "Armor"], true),
            script_type(SCORE, &["Points"], false),
        ];
        let mut types = ScriptTypeMap::new();
        for entry in &entries {
            let type_id = ScriptTypeId::from_raw_unchecked(entry.type_id);
            let size = entry.blob_size as usize;
            let name = format!("Game.Type{}", entry.type_id);
            types.register(type_id, name, entry.layout_fingerprint, CallbackMask::NONE);
            types.register_field_blob(type_id, size, 4, size);
        }
        let field_map = FieldMapResource::from_entries(entries);
        let catalog = discover_script_replication_catalog(&field_map, &types).unwrap();
        let mut world = World::new();
        world.register_component::<NetworkOwner>("NetworkOwner");
        world.insert_resource(types);
        world.insert_resource(field_map);
        world.insert_resource(ManagedScriptStore::new());
        world.insert_resource(NetworkEntityRegistry::new());
        let bridge = ReplicationBridgeSession::new();
        bridge.transition(SessionRole::Server, 1).unwrap();
        for peer in [FIRST, SECOND] {
            bridge.connect_peer(peer).unwrap();
        }
        Self {
            world,
            catalog,
            server: ServerReplication::new(),
            bridge,
            written: Vec::new(),
        }
    }

    fn attach(&mut self, entity: Entity, script: u64, numbers: &[i32]) {
        let type_id = ScriptTypeId::from_raw_unchecked(script);
        let fixed = numbers
            .iter()
            .flat_map(|number| number.to_le_bytes())
            .collect::<Vec<_>>();
        let size = fixed.len();
        let bits = u64::from(entity.generation()) << 32 | u64::from(entity.index());
        let slot = ScriptSlot::new(GCHandle(9), bits, CallbackMask::NONE);
        self.world
            .resource_mut::<ManagedScriptStore>()
            .insert(entity, type_id, ManagedScriptEntry::new(slot, fixed), size)
            .unwrap();
        managed_component::attach(&mut self.world, entity, type_id, true);
    }

    fn remove(&mut self, entity: Entity, script: u64) {
        let type_id = ScriptTypeId::from_raw_unchecked(script);
        self.world.resource_mut::<ManagedScriptStore>().remove(entity, type_id);
        managed_component::remove(&mut self.world, entity, type_id);
    }

    fn attachment(&self, entity: Entity, script: u64) -> u64 {
        self.world
            .resource::<ManagedScriptStore>()
            .get(entity, ScriptTypeId::from_raw_unchecked(script))
            .unwrap()
            .attachment_identity()
    }

    /// Reports a script as written, as the script hosts do.
    fn touch(&mut self, entity: Entity, script: u64) {
        let bits = u64::from(entity.generation()) << 32 | u64::from(entity.index());
        let layout = self.catalog.record(script).unwrap().layout_id().get();
        let owner = OwnerKey::script(bits, script, layout, self.attachment(entity, script)).unwrap();
        self.written.push(owner);
    }

    fn write(&mut self, entity: Entity, script: u64, field: usize, value: i32) {
        self.world
            .resource_mut::<ManagedScriptStore>()
            .fixed_fields_mut(entity, ScriptTypeId::from_raw_unchecked(script))
            .unwrap()[4 * field..4 * field + 4]
            .copy_from_slice(&value.to_le_bytes());
        self.touch(entity, script);
    }

    fn rename(&mut self, entity: Entity, name: &str) {
        let value = DynamicFieldValue::binary(string_payload(name));
        self.world
            .resource_mut::<ManagedScriptStore>()
            .dynamic_fields_mut(entity)
            .unwrap()
            .set(UNIT, "Name".to_owned(), value);
        self.touch(entity, UNIT);
    }

    fn unit(&mut self, numbers: [i32; 2], name: &str) -> Entity {
        let entity = self.world.spawn();
        self.attach(entity, UNIT, &numbers);
        self.rename(entity, name);
        entity
    }

    /// The last input that the server took from [`FIRST`] for the unit.
    fn accept_input(&mut self, entity: Entity, sequence: u32) {
        let id = self.world.resource::<NetworkEntityRegistry>().id_for(entity).unwrap();
        let input = AcceptedInput {
            entity,
            attachment: self.attachment(entity, UNIT),
            generation: self.bridge.status().generation,
            owner: FIRST,
            sequence: InputSeq(sequence),
        };
        let mut progress = ScriptInputProgress::default();
        progress.server.insert(NetworkScriptKey::new(id, UNIT).unwrap(), input);
        self.world.insert_resource(progress);
    }

    /// Every message of one emit in the order it was queued, as its client and
    /// its bytes.
    fn emit(&mut self, full_resync_required: bool) -> Vec<String> {
        let mutations = ScriptMutationBatch {
            full_resync_required,
            owner_resyncs: std::mem::take(&mut self.written),
            fields: Vec::new(),
        };
        let report = self
            .server
            .emit(
                &mut self.world,
                &self.catalog,
                &[FIRST, SECOND],
                &self.bridge,
                &mutations,
            )
            .unwrap();
        assert!(report.journal_covered());
        let mut messages = Vec::new();
        while let Some(length) = self.bridge.next_outbound_len().unwrap() {
            let mut bytes = vec![0; length];
            let lease = self.bridge.lease_outbound_into(&mut bytes).unwrap().unwrap();
            self.bridge.complete_outbound(lease.id, true).unwrap();
            let mut message = format!("{}:", lease.peer.0);
            for byte in bytes {
                write!(message, "{byte:02x}").unwrap();
            }
            messages.push(message);
        }
        messages
    }
}

#[test]
fn a_mix_of_changes_is_sent_as_these_bytes() {
    let mut served = Served::new();
    let both = served.unit([120, 5], "Ash");
    served.attach(both, SCORE, &[40]);
    served.world.add_component(both, NetworkOwner(FIRST));
    let unit = served.unit([80, -1], "Birch");
    let score = served.world.spawn();
    served.attach(score, SCORE, &[300]);
    let mut sent = vec![("spawns", served.emit(false))];

    served.write(both, UNIT, 1, 6);
    served.rename(unit, "Beech");
    served.write(score, SCORE, 0, 301);
    served.world.add_component(unit, NetworkOwner(SECOND));
    served.accept_input(both, 5);
    sent.push(("fields, an owner and an input", served.emit(false)));

    served.world.remove_resource::<ScriptInputProgress>();
    sent.push(("the script after its last input", served.emit(false)));

    served.touch(unit, UNIT);
    sent.push(("a write of the same value", served.emit(false)));

    served.remove(score, SCORE);
    served.remove(both, SCORE);
    served.write(both, UNIT, 0, 119);
    served.remove(unit, UNIT);
    served.attach(unit, UNIT, &[70, 0]);
    served.rename(unit, "Cedar");
    served.unit([1, 2], "");
    sent.push(("removals, a despawn, a new attachment and a spawn", served.emit(false)));

    served.write(both, UNIT, 0, 118);
    sent.push(("a full resync", served.emit(true)));

    let mut listed = String::new();
    for (change, messages) in sent {
        writeln!(listed, "{change}").unwrap();
        for message in messages {
            writeln!(listed, "{message}").unwrap();
        }
    }
    assert_eq!(listed, include_str!("wire_bytes.txt"));
}

#[test]
fn a_dynamic_field_that_is_not_canonical_reaches_no_client() {
    let mut served = Served::new();
    let unit = served.unit([1, 2], "Ash");
    assert_eq!(served.emit(false).len(), 2);

    let cut_short = DynamicFieldValue::binary(string_payload("Ash")[..6].to_vec());
    served
        .world
        .resource_mut::<ManagedScriptStore>()
        .dynamic_fields_mut(unit)
        .unwrap()
        .set(UNIT, "Name".to_owned(), cut_short);
    served.touch(unit, UNIT);
    let mutations = ScriptMutationBatch {
        full_resync_required: false,
        owner_resyncs: std::mem::take(&mut served.written),
        fields: Vec::new(),
    };
    let peers = [FIRST, SECOND];
    let result = served
        .server
        .emit(&mut served.world, &served.catalog, &peers, &served.bridge, &mutations);
    assert!(matches!(
        result,
        Err(ServerReplicationError::Script(
            ScriptReplicationError::MalformedDynamicField { .. }
        ))
    ));
    assert_eq!(served.bridge.next_outbound_len().unwrap(), None);
}
