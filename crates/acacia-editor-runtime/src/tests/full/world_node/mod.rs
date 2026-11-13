use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_asset::ImportTarget;
use acacia_binary::{Table, Value};
use acacia_core::{AssetId, ComponentTypeId, Entity};
use acacia_ecs::{LocalTransform2D, LocalTransform3D, World};
use acacia_editor_play::LiveNodeEdit;
use acacia_node::file::{SerializedReferenceEntry, SerializedReferenceTable};
use acacia_node::{
    DeserializeFn, NodeComponentDescriptor, NodeComponentRegistry, NodeData, NodeError, NodeFile,
    NodeHeader, NodeSettings, SerializeFn, TransformData2D, TransformData3D,
};
use acacia_script_cs::field_map::FieldMapResource;
use acacia_scripting_core::field_map::{
    DYNAMIC_TAG_STRING, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry, FieldEntry,
    dynamic_binary_to_value, seal_script_layout_fingerprint,
};
use acacia_scripting_core::script_host::{CallbackMask, GCHandle};
use acacia_scripting_core::script_packet::{
    DispatchControlRecord, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PacketHeader, PacketStatus,
    PacketView, ScriptDispatchControl, ScriptStorageEpoch,
};
use acacia_scripting_core::{
    FfiEntity, ManagedScriptEntry, ManagedScriptStore, PendingScriptFields, ScriptDispatcher,
    ScriptSlot, ScriptTypeId, ScriptTypeMap,
};
use glam::{Quat, Vec2, Vec3};
use uuid::Uuid;

use super::{apply_to_live_world as apply_to_world, canonicalize_file};

fn apply_to_live_world(
    world: &mut World,
    node: &NodeData,
    edit: &LiveNodeEdit,
) -> Result<(), acacia_editor_play::PlayError> {
    apply_to_world(
        world,
        node,
        edit,
        #[cfg(feature = "native-play")]
        None,
    )
}

#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-rendering3d"
))]
mod camera_assets;
mod cases;

thread_local! {
    static LIVE_APPLY_DISPATCH_EPOCHS: RefCell<Vec<(ScriptDispatchControl, u64)>> = const {
        RefCell::new(Vec::new())
    };
}

#[derive(Debug, Clone, Copy, PartialEq, acacia_ecs::Component)]
struct AtomicFirstComponent {
    value: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, acacia_ecs::Component)]
struct AtomicLateFailureComponent {
    value: i64,
}

fn atomic_component_error(component: &str, message: impl Into<String>) -> NodeError {
    NodeError::ComponentDeserialize {
        component: component.to_string(),
        message: message.into(),
    }
}

fn first_component_descriptor() -> NodeComponentDescriptor {
    let serialize: SerializeFn = Arc::new(|world, entity| {
        Ok(world
            .get_component::<AtomicFirstComponent>(entity)
            .map(|component| Value::Integer(component.value)))
    });
    let deserialize: DeserializeFn = Arc::new(|world, entity, value| {
        let value = value
            .as_integer()
            .ok_or_else(|| atomic_component_error("AtomicFirstComponent", "expected integer"))?;
        world.add_component(entity, AtomicFirstComponent { value });
        Ok(())
    });
    NodeComponentDescriptor::new(
        "AtomicFirst",
        ComponentTypeId::of::<AtomicFirstComponent>(),
        deserialize,
        Vec::new(),
    )
    .with_authoring(serialize, None)
}

fn late_failure_descriptor() -> NodeComponentDescriptor {
    let serialize: SerializeFn = Arc::new(|world, entity| {
        Ok(world
            .get_component::<AtomicLateFailureComponent>(entity)
            .map(|component| Value::Integer(component.value)))
    });
    let deserialize: DeserializeFn = Arc::new(|world, entity, value| {
        let value = value.as_integer().ok_or_else(|| {
            atomic_component_error("AtomicLateFailureComponent", "expected integer")
        })?;
        let component = AtomicLateFailureComponent { value };
        world.add_component(entity, component);
        if component.value == 99 {
            return Err(atomic_component_error(
                "AtomicLateFailureComponent",
                "injected late failure",
            ));
        }
        Ok(())
    });
    NodeComponentDescriptor::new(
        "AtomicLateFailure",
        ComponentTypeId::of::<AtomicLateFailureComponent>(),
        deserialize,
        Vec::new(),
    )
    .with_authoring(serialize, None)
}

unsafe extern "C" fn capture_live_apply_dispatch_epoch(
    packet_ptr: *mut u8,
    packet_len: u32,
) -> u32 {
    // SAFETY: This function is installed only as `ScriptDispatcher::dispatch_packet`, so it is
    // called under the `ManagedScriptDispatchPacketFn` contract: `packet_ptr` addresses one packet
    // buffer and `packet_len` is its full writable capacity. The dispatcher owns that buffer and
    // does not touch it during the call, so this unique mutable slice aliases nothing.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = PacketHeader::decode(packet).unwrap();
    let view = PacketView::decode_request(packet).unwrap();
    let controls = view
        .records::<DispatchControlRecord>(
            view.header().records_offset,
            view.header().record_count,
            "live apply controls",
        )
        .unwrap();
    LIVE_APPLY_DISPATCH_EPOCHS.with(|captured| {
        captured.borrow_mut().extend(
            controls
                .iter()
                .map(|control| (control.control, request.storage_epoch)),
        );
    });
    let _interleaved_world = ScriptStorageEpoch::default();
    packet.fill(0);
    PacketHeader {
        opcode: request.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status: PacketStatus::Ok,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        request_id: request.request_id,
        transaction_id: 0,
        storage_epoch: request.storage_epoch,
    }
    .encode(packet)
    .unwrap();
    u32::from(PacketStatus::Ok)
}

fn single_root_node_file(name: &str) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: name.to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: name.into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(TransformData3D::default()),
            transform_2d: None,
            components: Table::new(),
            scripts: Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    }
}

fn live_script_entry(type_id: ScriptTypeId) -> FieldBlobEntry {
    seal_script_layout_fingerprint(FieldBlobEntry {
        type_id: type_id.0,
        layout_fingerprint: 0,
        network_schema_id: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            type_tag: 0,
            replication: Default::default(),
            ecs_offset: 0,
            name: "Speed".to_string(),
        }],
        dynamic_fields: vec![DynamicFieldEntry {
            former_names: Vec::new(),
            kind: DynamicFieldKind::Scalar,
            replication: Default::default(),
            element_tag: 0,
            key_tag: 0,
            value_tag: DYNAMIC_TAG_STRING,
            name: "Label".to_string(),
            element_layout: vec![],
            key_layout: vec![],
            value_layout: vec![],
        }],
        default_blob: 1.0f32.to_le_bytes().to_vec(),
        dynamic_defaults: vec![],
    })
    .unwrap()
}

fn setup_live_script_world(attach: bool) -> (World, Entity, Uuid, ScriptTypeId, FieldBlobEntry) {
    let mut world = World::new();
    let entity = world.spawn();
    let node_id = world.assign_id(entity);
    world.insert_resource(NodeComponentRegistry::new());
    let type_id = ScriptTypeId(0xA11C_E001);
    let entry = live_script_entry(type_id);
    let mut field_map = FieldMapResource::from_entries(vec![entry.clone()]);
    field_map.register_name("Game.LiveScript".to_string(), type_id.0);
    world.insert_resource(field_map);
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        type_id,
        "Game.LiveScript".to_string(),
        entry.layout_fingerprint,
        CallbackMask::NONE,
    );
    script_types.register_field_blob(type_id, 4, 4, 4);
    world.insert_resource(script_types);
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(capture_live_apply_dispatch_epoch);
    world.insert_resource(dispatcher);
    world.insert_resource(ScriptStorageEpoch::default());
    let mut store = ManagedScriptStore::new();
    if attach {
        acacia_scripting_core::managed_component::attach(&mut world, entity, type_id, true);
        let slot = ScriptSlot::new(GCHandle(41), FfiEntity::from(entity).0, CallbackMask::NONE);
        store
            .insert(
                entity,
                type_id,
                ManagedScriptEntry::new(slot, 2.0f32.to_le_bytes().to_vec()),
                4,
            )
            .unwrap();
        store.set_lifecycle_active(entity, type_id, true).unwrap();
    }
    world.insert_resource(store);
    (world, entity, node_id, type_id, entry)
}

fn live_node(node_id: Uuid, scripts: Table) -> NodeData {
    NodeData {
        id: node_id,
        name: "Live".into(),
        order: 0,
        parent: None,
        dimension: None,
        transform_3d: None,
        transform_2d: None,
        components: Table::new(),
        scripts,
        refs: SerializedReferenceTable::new(),
        instance: None,
        overrides: None,
    }
}

fn desired_live_script(speed: f64, label: &str, enabled: bool) -> Table {
    let mut fields = Table::from_iter([
        ("Speed".to_string(), Value::Float(speed)),
        ("Label".to_string(), Value::String(label.to_string())),
    ]);
    acacia_node::set_component_table_enabled(&mut fields, enabled);
    Table::from_iter([("Game.LiveScript".to_string(), Value::Table(fields))])
}
