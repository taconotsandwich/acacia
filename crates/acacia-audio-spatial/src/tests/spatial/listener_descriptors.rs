use super::*;
use acacia_binary::Value;
use acacia_ecs::World;
use acacia_node::NodeComponent;
use acacia_node::node_component::equivalence::{descriptor_id_report, value_report};

/// The `DescriptorId` and the `FieldId`s of `AudioListener3D`, spelled out.
///
/// These UUIDs are a cross-process contract: baked node files and the managed
/// side address this component and its field by them. They are the values the
/// hand-written descriptor produced before the derive replaced it, so any
/// change to the descriptor key or the field name that would silently re-seed
/// them fails here instead. `Index` and `Weight` joined later under their own
/// names, so `Volume` keeps its id.
const LISTENER3D_DESCRIPTOR_PIN: &str = "\
key acacia.audio.AudioListener3D
id 7d10f196-1e7f-5a81-af9e-30f744d72c00
field 0 Index
  id 01f3acd1-82e8-5cad-a43e-d189eb45d68e
field 1 Weight
  id e79d3051-ba1b-59e2-9350-2d75cf305ab6
field 2 Volume
  id 3114e0b0-46ae-5425-92bf-c208cc44f9f6
field 3 ZoneLayers
  id a6e1a0bf-5743-570a-a7da-8a4d9ea39f23
";

/// The `DescriptorId` and the `FieldId`s of `AudioListener2D`.
const LISTENER2D_DESCRIPTOR_PIN: &str = "\
key acacia.audio.AudioListener2D
id 846d86cf-7816-59db-9f79-fb9b2d07174d
field 0 Index
  id 311a86eb-a232-5c4d-9c7c-dcffc31b2f69
field 1 Weight
  id 51b4b26f-fc72-5888-aa07-0e7dab856dff
field 2 Volume
  id 1eac9938-06ec-5d0f-8ae5-6859a20b3a57
field 3 ZoneLayers
  id c457777a-8488-550d-9502-bb9fc7dec9b8
";

/// The authored table a freshly added listener starts from. Both listeners
/// share it, because they share the adapter that spells the default.
const LISTENER_DEFAULT_VALUE_PIN: &str = "\
table
  Index = int 0
  Volume = float 1.0
  Weight = float 1.0
  ZoneLayers = int 4294967295
";

#[test]
fn listener3d_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_id_report(&AudioListener3D::component_descriptor()),
        LISTENER3D_DESCRIPTOR_PIN
    );
}

#[test]
fn listener2d_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_id_report(&AudioListener2D::component_descriptor()),
        LISTENER2D_DESCRIPTOR_PIN
    );
}

#[test]
fn listener3d_authored_default_is_unchanged() {
    assert_eq!(
        value_report(&AudioListener3D::default_component_value()),
        LISTENER_DEFAULT_VALUE_PIN
    );
}

#[test]
fn listener2d_authored_default_is_unchanged() {
    assert_eq!(
        value_report(&AudioListener2D::default_component_value()),
        LISTENER_DEFAULT_VALUE_PIN
    );
}

#[test]
fn invalid_indices_and_gains_are_rejected_before_a_component_is_added() {
    let mut world = World::new();
    world.register_component::<AudioListener3D>("AudioListener3D");
    let mut registry = NodeComponentRegistry::new();
    register_audio_listener_3d_descriptor(&mut registry);
    let descriptor = registry.get_by_name("AudioListener3D").unwrap();
    for (field, value) in [
        ("Index", Value::Integer(-1)),
        ("Index", Value::Integer(8)),
        ("Index", Value::Float(1.0)),
        ("Weight", Value::Float(-1.0)),
        ("Weight", Value::Float(f64::INFINITY)),
        ("Volume", Value::Float(f64::NAN)),
        ("Volume", Value::Float(f64::MAX)),
    ] {
        let entity = world.spawn();
        let mut table = Table::new();
        table.insert(field.into(), value);
        assert!((descriptor.deserialize_fn)(&mut world, entity, &Value::Table(table)).is_err());
        assert!(world.get_component::<AudioListener3D>(entity).is_none());
    }
}

#[test]
fn listener3d_descriptor_round_trips() {
    let mut world = World::new();
    world.register_component::<AudioListener3D>("AudioListener3D");
    let mut registry = NodeComponentRegistry::new();
    register_audio_listener_3d_descriptor(&mut registry);

    let entity = world.spawn();
    world.add_component(
        entity,
        AudioListener3D::default()
            .with_index(7)
            .unwrap()
            .with_weight(2.5)
            .unwrap()
            .with_volume(0.375)
            .unwrap(),
    );

    let descriptor = registry.get_by_name("AudioListener3D").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("AudioListener3D is present");
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

    let listener = world.get_component::<AudioListener3D>(loaded).unwrap();
    assert_eq!(
        (listener.index(), listener.weight(), listener.volume()),
        (7, 2.5, 0.375)
    );
}

#[test]
fn listener2d_descriptor_round_trips() {
    let mut world = World::new();
    world.register_component::<AudioListener2D>("AudioListener2D");
    let mut registry = NodeComponentRegistry::new();
    register_audio_listener_2d_descriptor(&mut registry);

    let entity = world.spawn();
    world.add_component(
        entity,
        AudioListener2D::default()
            .with_index(3)
            .unwrap()
            .with_weight(0.0)
            .unwrap()
            .with_volume(2.5)
            .unwrap(),
    );

    let descriptor = registry.get_by_name("AudioListener2D").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("AudioListener2D is present");
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

    let listener = world.get_component::<AudioListener2D>(loaded).unwrap();
    assert_eq!((listener.index(), listener.weight(), listener.volume()), (3, 0.0, 2.5));
}

/// A table carrying no `Volume` key decodes to full volume, not to the leaf
/// type's own zero: an unauthored listener still hears.
#[test]
fn absent_listener_fields_decode_to_primary_at_full_weight_and_volume() {
    let mut world = World::new();
    world.register_component::<AudioListener3D>("AudioListener3D");
    let mut registry = NodeComponentRegistry::new();
    register_audio_listener_3d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("AudioListener3D").unwrap();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(Table::new())).unwrap();

    let listener = world.get_component::<AudioListener3D>(entity).unwrap();
    assert_eq!((listener.index(), listener.weight(), listener.volume()), (0, 1.0, 1.0));
}

/// The adapter exists for this: the leaf `f32` conversion widens an integer
/// into a float, and the codec this replaced did not.
#[test]
fn volume_rejects_integer() {
    let mut world = World::new();
    world.register_component::<AudioListener3D>("AudioListener3D");
    let mut registry = NodeComponentRegistry::new();
    register_audio_listener_3d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("AudioListener3D").unwrap();
    let mut table = Table::new();
    table.insert("Volume".into(), Value::Integer(1));

    let error = (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(table))
        .expect_err("an integer volume is not a float");

    assert!(error.to_string().contains("field 'Volume' must be a float"));
    assert!(world.get_component::<AudioListener3D>(entity).is_none());
}

#[test]
fn non_table_value_is_rejected() {
    let mut world = World::new();
    world.register_component::<AudioListener2D>("AudioListener2D");
    let mut registry = NodeComponentRegistry::new();
    register_audio_listener_2d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("AudioListener2D").unwrap();

    let error = (descriptor.deserialize_fn)(&mut world, entity, &Value::Float(1.0))
        .expect_err("a listener is authored as a table");

    assert!(error.to_string().contains("expected value table"));
}
