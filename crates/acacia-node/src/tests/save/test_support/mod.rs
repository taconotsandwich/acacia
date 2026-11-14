use super::*;
#[cfg(feature = "dimension-3d")]
pub(super) use acacia_api_desc::FieldType;
pub(super) use acacia_ecs::World;
pub(super) use acacia_ecs::hierarchy::{Children, Parent};
#[cfg(feature = "dimension-3d")]
pub(super) use acacia_ecs::transform3d::LocalTransform3D;
#[cfg(feature = "managed-scripting")]
pub(super) use acacia_scripting_core::field_map::{
    AggregateLeaf, DYNAMIC_TAG_I32, DYNAMIC_TAG_STRING, DynamicFieldEntry, DynamicFieldKind,
    FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldEntry, dynamic_value_to_binary,
};
#[cfg(feature = "managed-scripting")]
pub(super) use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
#[cfg(feature = "managed-scripting")]
pub(super) use acacia_scripting_core::{
    DynamicFieldValue, DynamicScriptFields, FfiEntity, GCHandle, ManagedScriptEntry,
    ManagedScriptStore, ScriptSlot,
};
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
pub(super) use glam::Vec2;
#[cfg(feature = "dimension-3d")]
pub(super) use glam::{Quat, Vec3};
pub(super) use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, acacia_ecs::Component)]
#[component(enableable)]
pub(super) struct Speed {
    pub(super) value: f32,
}

pub(super) fn setup_world() -> World {
    let mut world = World::new();
    #[cfg(feature = "dimension-3d")]
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<NodeDimension>("NodeDimension");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<Speed>("Speed");
    world
}

#[cfg(feature = "managed-scripting")]
pub(super) fn canonical_field_blob(entry: FieldBlobEntry) -> FieldBlobEntry {
    acacia_scripting_core::field_map::seal_script_layout_fingerprint(entry).unwrap()
}

#[cfg(feature = "managed-scripting")]
pub(super) fn insert_managed_script(
    world: &mut World,
    entity: Entity,
    script_type_id: ScriptTypeId,
    fixed_fields: Vec<u8>,
    dynamic_fields: DynamicScriptFields,
) {
    if world.get_resource::<ManagedScriptStore>().is_none() {
        world.insert_resource(ManagedScriptStore::new());
    }
    let fixed_size = fixed_fields.len();
    let slot = ScriptSlot::new(GCHandle(1), FfiEntity::from(entity).0, CallbackMask::ALL);
    acacia_scripting_core::managed_component::attach(world, entity, script_type_id, true);
    let store = world.resource_mut::<ManagedScriptStore>();
    store
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot, fixed_fields),
            fixed_size,
        )
        .unwrap();
    *store.dynamic_fields_mut(entity).unwrap() = dynamic_fields;
}

/// Spawn a 3D node: stamps the authoritative `NodeDimension::D3` marker and
/// the matching `LocalTransform3D`, mirroring `create_node` for tests that
/// need a specific transform.
#[cfg(feature = "dimension-3d")]
pub(super) fn spawn_3d(world: &mut World, transform: LocalTransform3D) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, NodeDimension::D3);
    world.add_component(entity, transform);
    entity
}

#[cfg(feature = "managed-scripting")]
pub(super) fn aggregate_value(known_name: &str, known_value: i64) -> acacia_binary::Value {
    acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
        known_name.to_string(),
        acacia_binary::Value::Integer(known_value),
    )]))
}

#[cfg(feature = "managed-scripting")]
pub(super) fn aggregate_value_with_unknown(
    known_name: &str,
    known_value: i64,
    unknown_value: &str,
) -> acacia_binary::Value {
    let mut value = aggregate_value(known_name, known_value)
        .as_table()
        .cloned()
        .unwrap();
    value.insert(
        "Future".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "Label".to_string(),
            acacia_binary::Value::String(unknown_value.to_string()),
        )])),
    );
    acacia_binary::Value::Table(value)
}

#[cfg(feature = "managed-scripting")]
pub(super) fn dictionary_row(key: i64, value: acacia_binary::Value) -> acacia_binary::Value {
    acacia_binary::Value::Table(acacia_binary::Table::from_iter([
        ("Key".to_string(), acacia_binary::Value::Integer(key)),
        ("Value".to_string(), value),
    ]))
}

#[cfg(feature = "managed-scripting")]
pub(super) fn aggregate_layout(path: &str) -> Vec<AggregateLeaf> {
    vec![AggregateLeaf {
        path: path.to_string(),
        tag: DYNAMIC_TAG_I32,
        former_names: Vec::new(),
    }]
}

#[cfg(feature = "managed-scripting")]
pub(super) fn dynamic_field(kind: DynamicFieldKind, name: &str) -> DynamicFieldEntry {
    DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind,
        element_tag: 0,
        key_tag: 0,
        value_tag: 0,
        name: name.to_string(),
        element_layout: vec![],
        key_layout: vec![],
        value_layout: vec![],
    }
}

#[cfg(all(feature = "managed-scripting", feature = "dimension-3d"))]
pub(super) fn save_active_dynamic_script(
    fields: Vec<DynamicFieldEntry>,
    live: acacia_binary::Table,
    authored: acacia_binary::Table,
) -> acacia_binary::Table {
    let mut world = setup_world();
    let entity = spawn_3d(&mut world, LocalTransform3D::default());
    world.assign_id(entity);

    let script_type_id = ScriptTypeId(0xD1A0_0001);
    let field_entry = canonical_field_blob(FieldBlobEntry {
        network_schema_id: 0,
        type_id: script_type_id.0,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: vec![],
        dynamic_fields: fields.clone(),
        default_blob: vec![],
        dynamic_defaults: vec![],
    });
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        script_type_id,
        "DynamicScript".to_string(),
        field_entry.layout_fingerprint,
        CallbackMask::ALL,
    );
    world.insert_resource(script_types);

    let mut dynamic = DynamicScriptFields::default();
    for field in &fields {
        let Some(value) = live.get(&field.name) else {
            continue;
        };
        let bytes = dynamic_value_to_binary(value, field).unwrap();
        dynamic.set(
            script_type_id.0,
            field.name.clone(),
            DynamicFieldValue::binary(bytes),
        );
    }
    let mut field_map = FieldMapResource::from_entries(vec![field_entry]);
    field_map.register_name("DynamicScript".to_string(), script_type_id.0);
    world.insert_resource(field_map);
    insert_managed_script(&mut world, entity, script_type_id, Vec::new(), dynamic);

    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(
        "DynamicScript".to_string(),
        acacia_binary::binary_value::encode_table(&authored).unwrap(),
    );
    PendingScriptFields::register(&mut world);
    world.add_component(entity, pending);

    save_node(
        &world,
        &NodeComponentRegistry::new(),
        Uuid::new_v4(),
        "Dynamic",
        &[entity],
    )
    .unwrap()
    .nodes
    .remove(0)
    .scripts
    .remove("DynamicScript")
    .unwrap()
    .as_table()
    .unwrap()
    .clone()
}
