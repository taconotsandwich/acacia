use acacia_binary::{Table, Value, binary_value::encode_table};
use acacia_ecs::{ComponentTypeId, Entity, World, WorldAccess};
use acacia_script_rs::{
    ScriptFieldAccess, ScriptFieldAccessError, read_component, register_script_components,
};

use super::{Collector, Holder, derived, id_of, load};

fn holder() -> (World, Entity, ComponentTypeId, ScriptFieldAccess) {
    let mut registry = load();
    let mut world = World::new();
    register_script_components(&mut world, &mut registry).unwrap();
    let entry = registry.get(id_of(&derived("Holder"))).unwrap();
    let component = entry.component_type_id().unwrap();
    let entity = world.spawn();
    world
        .add_boxed_component_by_id(
            entity,
            component,
            Box::new(Holder {
                label: 42,
                name: "before".into(),
                _internal: true,
                ..Holder::default()
            }),
        )
        .unwrap();
    (world, entity, component, entry.field_access().unwrap())
}

#[test]
fn generated_bindings_stage_updates_without_touching_live_storage() {
    let (mut world, entity, component, access) = holder();
    let cursor = world.change_cursor();
    let before = (access.capture)(&world, entity, component).unwrap();
    assert_eq!(
        before,
        vec![
            ("label".into(), Value::Integer(42)),
            ("name".into(), Value::String("before".into())),
            ("target".into(), Value::String(String::new())),
        ]
    );
    let payload = encode_table(&Table::from([("label".into(), Value::Integer(7))])).unwrap();
    let staged = (access.prepare)(&world, Some(entity), component, &payload).unwrap();
    let value = staged.downcast_ref::<Holder>().unwrap();
    assert_eq!(value.label, 7);
    assert_eq!(value.name, "before");
    assert!(value._internal);
    assert_eq!((access.capture)(&world, entity, component).unwrap(), before);
    assert_eq!(world.change_cursor(), cursor);

    world
        .add_boxed_component_by_id(entity, component, staged)
        .unwrap();
    assert_eq!(
        read_component::<Holder>(WorldAccess::from_shared(&world), entity, component)
            .unwrap()
            .label,
        7,
    );
    assert_ne!(world.change_cursor(), cursor);
}

#[test]
fn invalid_update_or_missing_attachment_cannot_change_the_live_script() {
    let (mut world, entity, component, access) = holder();
    let cursor = world.change_cursor();
    let before = (access.capture)(&world, entity, component).unwrap();
    let invalid = encode_table(&Table::from([
        ("label".into(), Value::Integer(7)),
        ("name".into(), Value::Integer(8)),
    ]))
    .unwrap();
    assert_eq!(
        (access.prepare)(&world, Some(entity), component, &invalid).err(),
        Some(ScriptFieldAccessError::FieldTypeMismatch),
    );
    assert_eq!(
        (access.prepare)(&world, Some(entity), component, b"bad AVAL").err(),
        Some(ScriptFieldAccessError::InvalidPayload),
    );
    assert_eq!((access.capture)(&world, entity, component).unwrap(), before);
    assert_eq!(world.change_cursor(), cursor);
    world.despawn(entity);
    assert_eq!(
        (access.prepare)(
            &world,
            Some(entity),
            component,
            &encode_table(&Table::new()).unwrap()
        )
        .err(),
        Some(ScriptFieldAccessError::MissingComponent),
    );
    assert_eq!(
        (access.capture)(&world, entity, component).err(),
        Some(ScriptFieldAccessError::MissingComponent),
    );
}

#[test]
fn captured_dynamic_fields_initialize_a_new_typed_script() {
    let mut registry = load();
    let mut world = World::new();
    register_script_components(&mut world, &mut registry).unwrap();
    let entry = registry.get(id_of(&derived("Collector"))).unwrap();
    let component = entry.component_type_id().unwrap();
    let access = entry.field_access().unwrap();
    let entity = world.spawn();
    world
        .add_boxed_component_by_id(
            entity,
            component,
            Box::new(Collector {
                weights: vec![0.25, 1.5],
                tags: vec!["first".into(), "second".into()],
                label: "shared state".into(),
                ..Collector::default()
            }),
        )
        .unwrap();
    let fields = (access.capture)(&world, entity, component).unwrap();
    let staged = (access.prepare)(
        &world,
        None,
        component,
        &encode_table(&fields.iter().cloned().collect()).unwrap(),
    )
    .unwrap();
    let replica = world.spawn();
    world
        .add_boxed_component_by_id(replica, component, staged)
        .unwrap();
    world.despawn(entity);
    assert_eq!(
        (access.capture)(&world, replica, component).unwrap(),
        fields
    );
}

#[cfg(feature = "replication")]
#[test]
fn native_fields_round_trip_through_the_canonical_script_codec() {
    use acacia_script_rs::replication::{
        capture_script_fields, prepare_script_fields, script_field_metadata,
    };
    use acacia_scripting_core::field_map::{
        canonical_network_schema_id, canonical_script_layout_fingerprint,
    };
    let mut registry = load();
    let mut world = World::new();
    register_script_components(&mut world, &mut registry).unwrap();
    let entry = registry.get(id_of(&derived("Holder"))).unwrap();
    let metadata = script_field_metadata(entry).unwrap();
    assert_eq!(
        metadata.layout_fingerprint,
        canonical_script_layout_fingerprint(&metadata).unwrap()
    );
    assert_eq!(
        metadata.network_schema_id,
        canonical_network_schema_id(&metadata).unwrap()
    );
    assert_ne!(metadata.network_schema_id, 0);
    assert!(
        metadata
            .fields
            .iter()
            .find(|field| field.name == "label")
            .unwrap()
            .replication
            .replicated
    );
    assert!(!metadata.dynamic_fields[0].replication.replicated);
    let component = entry.component_type_id().unwrap();
    let entity = world.spawn();
    world
        .add_boxed_component_by_id(
            entity,
            component,
            Box::new(Holder {
                label: 42,
                name: "local label".into(),
                _internal: true,
                ..Holder::default()
            }),
        )
        .unwrap();
    let mut snapshot = capture_script_fields(&world, entity, entry, &metadata).unwrap();
    snapshot.fixed[..4].copy_from_slice(&19u32.to_le_bytes());
    let staged = prepare_script_fields(&world, Some(entity), entry, &metadata, &snapshot).unwrap();
    let staged = staged.downcast_ref::<Holder>().unwrap();
    assert_eq!(staged.label, 19);
    assert_eq!(staged.name, "local label");
    assert!(staged._internal);
    assert_eq!(
        (entry.field_access().unwrap().capture)(&world, entity, component).unwrap()[0].1,
        Value::Integer(42)
    );

    let collector = registry.get(id_of(&derived("Collector"))).unwrap();
    let metadata = script_field_metadata(collector).unwrap();
    let weights = metadata
        .dynamic_fields
        .iter()
        .find(|field| field.name == "weights")
        .unwrap();
    assert!(weights.replication.replicated && weights.replication.predict);
}
