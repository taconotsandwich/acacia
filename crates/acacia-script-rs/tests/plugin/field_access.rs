use acacia_ecs::{ComponentTypeId, Entity, World, WorldAccess};
use acacia_script_rs::{
    read_component, register_script_components, ScriptFieldAccess, ScriptFieldAccessError,
};
use acacia_scripting_core::{encode_fields, AuthoredValue};

use super::{derived, id_of, load, Collector, Holder};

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
            ("label".into(), AuthoredValue::Integer(42)),
            ("name".into(), AuthoredValue::Str("before".into())),
            ("target".into(), AuthoredValue::Str(String::new())),
        ]
    );
    let payload = encode_fields(&[("label".into(), AuthoredValue::Integer(7))]);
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
    let invalid = encode_fields(&[
        ("label".into(), AuthoredValue::Integer(7)),
        ("name".into(), AuthoredValue::Integer(8)),
    ]);
    assert_eq!(
        (access.prepare)(&world, Some(entity), component, &invalid).err(),
        Some(ScriptFieldAccessError::FieldTypeMismatch),
    );
    assert_eq!(
        (access.prepare)(&world, Some(entity), component, b"bad TLV").err(),
        Some(ScriptFieldAccessError::InvalidPayload),
    );
    assert_eq!((access.capture)(&world, entity, component).unwrap(), before);
    assert_eq!(world.change_cursor(), cursor);
    world.despawn(entity);
    assert_eq!(
        (access.prepare)(&world, Some(entity), component, &encode_fields(&[])).err(),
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
    let staged = (access.prepare)(&world, None, component, &encode_fields(&fields)).unwrap();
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
