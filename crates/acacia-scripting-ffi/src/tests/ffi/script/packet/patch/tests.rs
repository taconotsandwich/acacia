use acacia_script_fields::field_map::{
    DYNAMIC_TAG_I32, DYNAMIC_TAG_STRING, DynamicFieldDefault, DynamicFieldKind, FieldEntry,
};
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::ManagedScriptEntry;
use acacia_scripting_core::script_packet::wire::{Opcode, PacketHeader, WireRecord};
use acacia_scripting_core::script_slot::ScriptSlot;
use {acacia_script_fields::reference_table::GCHandle, acacia_scripting_core::script_host::CallbackMask};

use super::*;
use crate::ffi::script::fields::register_field_blob_layout;
use crate::ffi::script::packet::owner::ScriptPacketRevisionStore;

const TYPE_ID: u64 = 0x1234;
const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;

#[test]
fn mixed_patch_invalid_dynamic_payload_keeps_fixed_storage_unchanged() {
    let mut world = World::new();
    let entity = world.spawn();
    let mut types = ScriptTypeMap::new();
    types.register(
        ScriptTypeId::from_raw_unchecked(TYPE_ID),
        "Game.PacketAtomic".to_owned(),
        TEST_LAYOUT_FINGERPRINT,
        CallbackMask::NONE,
    );
    world.insert_resource(types);
    assert_eq!(
        register_field_blob_layout(&mut world, ScriptTypeId::from_raw_unchecked(TYPE_ID), 4, 4),
        acacia_scripting_core::StatusCode::Ok
    );
    let initial_fixed = 7i32.to_le_bytes();
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            ScriptTypeId::from_raw_unchecked(TYPE_ID),
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(1), FfiEntity::from(entity).0, CallbackMask::NONE),
                initial_fixed.to_vec(),
            ),
            initial_fixed.len(),
        )
        .unwrap();
    world.insert_resource(store);
    let blob = acacia_script_fields::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: TYPE_ID,
        layout_fingerprint: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_I32,
            ecs_offset: 0,
            name: "Value".to_owned(),
        }],
        dynamic_fields: vec![DynamicFieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            kind: DynamicFieldKind::Scalar,
            element_tag: 0,
            key_tag: 0,
            value_tag: DYNAMIC_TAG_STRING,
            name: "Name".to_owned(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        }],
        default_blob: initial_fixed.to_vec(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Name".to_owned(),
            bytes: (-1i32).to_le_bytes().to_vec(),
        }],
    })
    .expect("seal canonical v1 field-map fixture");
    let fields = FieldMapResource::from_entries(vec![blob]);
    let layout_id = fields.script_packet_layout_id(TYPE_ID).unwrap();
    world.insert_resource(fields);
    world.insert_resource(ScriptStorageEpoch::default());
    world.insert_resource(ScriptPacketRevisionStore::default());
    let initial_epoch = world.resource::<ScriptStorageEpoch>().get();

    let attachment_identity = world
        .resource::<ManagedScriptStore>()
        .get(entity, ScriptTypeId::from_raw_unchecked(TYPE_ID))
        .unwrap()
        .attachment_identity();
    let owner = OwnerKey::script(FfiEntity::from(entity).0, TYPE_ID, layout_id, attachment_identity).unwrap();
    let mut packet = vec![0; 205];
    PatchOwnerRecord {
        owner,
        expected_owner_revision: 1,
        patches_offset: 128,
        patch_count: 2,
    }
    .encode(&mut packet[64..128])
    .unwrap();
    NonReferencePatch {
        field_id: 1,
        flags: 0,
        expected_field_revision: 1,
        value_offset: 192,
        value_length: 4,
    }
    .encode(&mut packet[128..160])
    .unwrap();
    NonReferencePatch {
        field_id: 2,
        flags: 0,
        expected_field_revision: 1,
        value_offset: 200,
        value_length: 5,
    }
    .encode(&mut packet[160..192])
    .unwrap();
    packet[192..196].copy_from_slice(&9i32.to_le_bytes());
    packet[200..205].copy_from_slice(&[2, 0, 0, 0, b'x']);
    let mut header = PacketHeader::request(Opcode::PatchNonReference, 1);
    header.used_bytes = packet.len() as u32;
    header.record_count = 1;
    header.records_offset = 64;
    header.payload_offset = 128;
    header.payload_length = 77;
    header.encode(&mut packet).unwrap();
    let view = PacketView::decode_request(&packet).unwrap();

    let failure = handle(&view, &mut world).unwrap_err();
    assert_eq!(failure.status, PacketStatus::InvalidPacket);
    assert_eq!(
        world
            .resource::<ManagedScriptStore>()
            .get(entity, ScriptTypeId::from_raw_unchecked(TYPE_ID))
            .unwrap()
            .fixed_fields(),
        initial_fixed
    );
    assert_eq!(world.resource::<ScriptStorageEpoch>().get(), initial_epoch);
}
