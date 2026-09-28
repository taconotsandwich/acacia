use super::*;
use acacia_binary::Value;
use acacia_ecs::World;
use acacia_node::node_component::equivalence::{descriptor_report, value_report};
use acacia_node::NodeComponent;

/// The `DescriptorId` and the `FieldId` of `AudioListener3D`, spelled out.
///
/// These UUIDs are a cross-process contract: baked node files and the managed
/// side address this component and its field by them. They are the values the
/// hand-written descriptor produced before the derive replaced it, so any
/// change to the descriptor key or the field name that would silently re-seed
/// them fails here instead.
const LISTENER3D_DESCRIPTOR_PIN: &str = "\
component AudioListener3D
key acacia.audio.AudioListener3D
id 7d10f196-1e7f-5a81-af9e-30f744d72c00
display AudioListener3D
category Audio
classification ComponentClassification { authoring: true, runtime_only: false, hidden: false, serializable: true, script_visible: true }
dimension Requires3D
required 0
layout_hash None
field 0 Volume
  id 3114e0b0-46ae-5425-92bf-c208cc44f9f6
  type F32
  display Volume
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
";

/// The `DescriptorId` and the `FieldId` of `AudioListener2D`.
const LISTENER2D_DESCRIPTOR_PIN: &str = "\
component AudioListener2D
key acacia.audio.AudioListener2D
id 846d86cf-7816-59db-9f79-fb9b2d07174d
display AudioListener2D
category Audio
classification ComponentClassification { authoring: true, runtime_only: false, hidden: false, serializable: true, script_visible: true }
dimension Requires2D
required 0
layout_hash None
field 0 Volume
  id 1eac9938-06ec-5d0f-8ae5-6859a20b3a57
  type F32
  display Volume
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
";

/// The authored table a freshly added listener starts from. Both listeners
/// share it, because they share the adapter that spells the default.
const LISTENER_DEFAULT_VALUE_PIN: &str = "\
table
  Volume = float 1.0
";

#[test]
fn listener3d_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_report(&AudioListener3D::component_descriptor()),
        LISTENER3D_DESCRIPTOR_PIN
    );
}

#[test]
fn listener2d_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_report(&AudioListener2D::component_descriptor()),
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
fn listener3d_descriptor_round_trips() {
    let mut world = World::new();
    world.register_enableable_component::<AudioListener3D>("AudioListener3D");
    let mut registry = NodeComponentRegistry::new();
    register_audio_listener3d_descriptor(&mut registry);

    let entity = world.spawn();
    world.add_component(entity, AudioListener3D { volume: 0.375 });

    let descriptor = registry.get_by_name("AudioListener3D").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("AudioListener3D is present");
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

    let listener = world.get_component::<AudioListener3D>(loaded).unwrap();
    assert_eq!(listener.volume, 0.375);
}

#[test]
fn listener2d_descriptor_round_trips() {
    let mut world = World::new();
    world.register_enableable_component::<AudioListener2D>("AudioListener2D");
    let mut registry = NodeComponentRegistry::new();
    register_audio_listener2d_descriptor(&mut registry);

    let entity = world.spawn();
    world.add_component(entity, AudioListener2D { volume: 2.5 });

    let descriptor = registry.get_by_name("AudioListener2D").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("AudioListener2D is present");
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

    let listener = world.get_component::<AudioListener2D>(loaded).unwrap();
    assert_eq!(listener.volume, 2.5);
}

/// A table carrying no `Volume` key decodes to full volume, not to the leaf
/// type's own zero: an unauthored listener still hears.
#[test]
fn absent_volume_key_decodes_to_full_volume() {
    let mut world = World::new();
    world.register_enableable_component::<AudioListener3D>("AudioListener3D");
    let mut registry = NodeComponentRegistry::new();
    register_audio_listener3d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("AudioListener3D").unwrap();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(Table::new())).unwrap();

    let listener = world.get_component::<AudioListener3D>(entity).unwrap();
    assert_eq!(listener.volume, 1.0);
}

/// The adapter exists for this: the leaf `f32` conversion widens an integer
/// into a float, and the codec this replaced did not.
#[test]
fn volume_rejects_integer() {
    let mut world = World::new();
    world.register_enableable_component::<AudioListener3D>("AudioListener3D");
    let mut registry = NodeComponentRegistry::new();
    register_audio_listener3d_descriptor(&mut registry);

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
    world.register_enableable_component::<AudioListener2D>("AudioListener2D");
    let mut registry = NodeComponentRegistry::new();
    register_audio_listener2d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("AudioListener2D").unwrap();

    let error = (descriptor.deserialize_fn)(&mut world, entity, &Value::Float(1.0))
        .expect_err("a listener is authored as a table");

    assert!(error.to_string().contains("expected value table"));
}
