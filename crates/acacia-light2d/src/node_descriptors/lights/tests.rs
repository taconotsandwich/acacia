use super::*;
use acacia_binary::Value;
use acacia_ecs::World;
use acacia_node::node_component::equivalence::{descriptor_report, value_report};
use acacia_node::NodeComponent;

/// The `DescriptorId` and every `FieldId` of `AmbientLight2D`, spelled out.
///
/// These UUIDs are a cross-process contract: baked node files and the managed
/// side address this component and its fields by them. They are the values the
/// hand-written descriptor produced before the derive replaced it, so any
/// change to the descriptor key, the field names or the field order that would
/// silently re-seed them fails here instead.
const AMBIENT_DESCRIPTOR_PIN: &str = "\
component AmbientLight2D
key acacia.render2d.AmbientLight2D
id 3a7481b8-9971-560a-85e6-16205a17860b
display AmbientLight2D
category Rendering
classification ComponentClassification { authoring: true, runtime_only: false, hidden: false, serializable: true, script_visible: true }
dimension Requires2D
required 0
layout_hash None
field 0 Enabled
  id 070a84b0-06c4-5d8c-b4e7-f367a400cf2d
  type Bool
  display Enabled
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 1 ColorR
  id a32a2cff-e819-525b-9bfb-5e3773d1444a
  type F32
  display Color R
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 2 ColorG
  id d6b2c3c6-49c1-5871-a6ea-e3fb91cb6312
  type F32
  display Color G
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 3 ColorB
  id db91678b-af1f-5f73-b105-692f9238f06f
  type F32
  display Color B
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 4 Intensity
  id 80ce3d21-9ece-5f31-9774-ca7eb8a35542
  type F32
  display Intensity
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
";

/// The `DescriptorId` and every `FieldId` of `DirectionalLight2D`.
const DIRECTIONAL_DESCRIPTOR_PIN: &str = "\
component DirectionalLight2D
key acacia.render2d.DirectionalLight2D
id cbff8a3d-9f06-5466-a88c-5a7f8e62e373
display DirectionalLight2D
category Rendering
classification ComponentClassification { authoring: true, runtime_only: false, hidden: false, serializable: true, script_visible: true }
dimension Requires2D
required 0
layout_hash None
field 0 Enabled
  id ade318d5-77e1-5a55-ae66-18c07d32e40e
  type Bool
  display Enabled
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 1 ColorR
  id 89a03b5b-a89e-5852-aadc-969d5dd76519
  type F32
  display Color R
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 2 ColorG
  id 4fffb2b2-6c33-5066-92e5-e89af7b88a4d
  type F32
  display Color G
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 3 ColorB
  id 5ea2f4d8-49e8-53c0-bb2e-ba25fdb4bbcf
  type F32
  display Color B
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 4 Intensity
  id 8387cfa3-9a79-57f0-a57f-33b7529ba0c0
  type F32
  display Intensity
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 5 DirectionX
  id b08e0096-4108-55a1-842f-9d2f44ca8aff
  type F32
  display Direction X
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 6 DirectionY
  id dafc7482-e911-5a6c-a0e3-9fa3d4be25eb
  type F32
  display Direction Y
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
";

/// The `DescriptorId` and every `FieldId` of `PointLight2D`.
const POINT_DESCRIPTOR_PIN: &str = "\
component PointLight2D
key acacia.render2d.PointLight2D
id 156fcc4d-5897-5156-9759-e55373ed490c
display PointLight2D
category Rendering
classification ComponentClassification { authoring: true, runtime_only: false, hidden: false, serializable: true, script_visible: true }
dimension Requires2D
required 0
layout_hash None
field 0 Enabled
  id f1cf134b-9386-5609-9d19-3e5c7ed9cbc5
  type Bool
  display Enabled
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 1 ColorR
  id fad716fb-97f8-5f6e-be8d-40e39500cc50
  type F32
  display Color R
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 2 ColorG
  id b05feeaf-d1f8-52b0-ba0e-9b9a9256f83d
  type F32
  display Color G
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 3 ColorB
  id 5ad7f862-b42e-5506-a38a-93220138dab3
  type F32
  display Color B
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 4 Intensity
  id a9f67757-e9b8-55c2-b82c-915390ebb199
  type F32
  display Intensity
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 5 Radius
  id 05755e80-767e-559d-a8c7-90cba0eb5ac5
  type F32
  display Radius
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 6 Falloff
  id 9552711d-74db-5cd6-b93c-4a4b821b5a16
  type F32
  display Falloff
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
";

/// The authored table a freshly added `AmbientLight2D` starts from.
const AMBIENT_DEFAULT_VALUE_PIN: &str = "\
table
  ColorB = float 1.0
  ColorG = float 1.0
  ColorR = float 1.0
  Enabled = bool true
  Intensity = float 1.0
";

/// The authored table a freshly added `DirectionalLight2D` starts from.
const DIRECTIONAL_DEFAULT_VALUE_PIN: &str = "\
table
  ColorB = float 1.0
  ColorG = float 1.0
  ColorR = float 1.0
  DirectionX = float 0.0
  DirectionY = float -1.0
  Enabled = bool true
  Intensity = float 1.0
";

/// The authored table a freshly added `PointLight2D` starts from.
const POINT_DEFAULT_VALUE_PIN: &str = "\
table
  ColorB = float 1.0
  ColorG = float 1.0
  ColorR = float 1.0
  Enabled = bool true
  Falloff = float 1.0
  Intensity = float 1.0
  Radius = float 5.0
";

#[test]
fn ambient_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_report(&AmbientLight2D::component_descriptor()),
        AMBIENT_DESCRIPTOR_PIN
    );
}

#[test]
fn directional_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_report(&DirectionalLight2D::component_descriptor()),
        DIRECTIONAL_DESCRIPTOR_PIN
    );
}

#[test]
fn point_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_report(&PointLight2D::component_descriptor()),
        POINT_DESCRIPTOR_PIN
    );
}

#[test]
fn ambient_authored_default_is_unchanged() {
    assert_eq!(
        value_report(&AmbientLight2D::default_component_value()),
        AMBIENT_DEFAULT_VALUE_PIN
    );
}

#[test]
fn directional_authored_default_is_unchanged() {
    assert_eq!(
        value_report(&DirectionalLight2D::default_component_value()),
        DIRECTIONAL_DEFAULT_VALUE_PIN
    );
}

#[test]
fn point_authored_default_is_unchanged() {
    assert_eq!(
        value_report(&PointLight2D::default_component_value()),
        POINT_DEFAULT_VALUE_PIN
    );
}

#[test]
fn ambient_descriptor_round_trips() {
    let mut world = World::new();
    world.register_component::<AmbientLight2D>("AmbientLight2D");
    let mut registry = NodeComponentRegistry::new();
    register_ambient_light2d_descriptor(&mut registry);

    let entity = world.spawn();
    world.add_component(
        entity,
        AmbientLight2D {
            enabled: false,
            color: Vec3::new(0.1, 0.2, 0.3),
            intensity: 0.4,
        },
    );

    let descriptor = registry.get_by_name("AmbientLight2D").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("AmbientLight2D is present");
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

    let light = world.get_component::<AmbientLight2D>(loaded).unwrap();
    assert!(!light.enabled);
    assert_eq!(light.color, Vec3::new(0.1, 0.2, 0.3));
    assert_eq!(light.intensity, 0.4);
}

#[test]
fn directional_descriptor_round_trips() {
    let mut world = World::new();
    world.register_component::<DirectionalLight2D>("DirectionalLight2D");
    let mut registry = NodeComponentRegistry::new();
    register_directional_light2d_descriptor(&mut registry);

    let entity = world.spawn();
    world.add_component(
        entity,
        DirectionalLight2D {
            enabled: false,
            color: Vec3::new(0.8, 0.9, 1.0),
            intensity: 0.5,
            direction: Vec2::new(1.0, 0.0),
        },
    );

    let descriptor = registry.get_by_name("DirectionalLight2D").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("DirectionalLight2D is present");
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

    let light = world.get_component::<DirectionalLight2D>(loaded).unwrap();
    assert!(!light.enabled);
    assert_eq!(light.color, Vec3::new(0.8, 0.9, 1.0));
    assert_eq!(light.intensity, 0.5);
    assert_eq!(light.direction, Vec2::new(1.0, 0.0));
}

#[test]
fn point_descriptor_round_trips() {
    let mut world = World::new();
    world.register_component::<PointLight2D>("PointLight2D");
    let mut registry = NodeComponentRegistry::new();
    register_point_light2d_descriptor(&mut registry);

    let entity = world.spawn();
    world.add_component(
        entity,
        PointLight2D {
            enabled: false,
            color: Vec3::new(1.0, 0.5, 0.25),
            intensity: 2.0,
            radius: 10.0,
            falloff: 2.0,
        },
    );

    let descriptor = registry.get_by_name("PointLight2D").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("PointLight2D is present");
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

    let light = world.get_component::<PointLight2D>(loaded).unwrap();
    assert!(!light.enabled);
    assert_eq!(light.color, Vec3::new(1.0, 0.5, 0.25));
    assert_eq!(light.intensity, 2.0);
    assert_eq!(light.radius, 10.0);
    assert_eq!(light.falloff, 2.0);
}

/// A table carrying none of the group's keys decodes to white pointing down,
/// not to the channel type's own zero: an unauthored light still emits.
#[test]
fn absent_group_keys_decode_to_their_own_defaults() {
    let mut world = World::new();
    world.register_component::<DirectionalLight2D>("DirectionalLight2D");
    let mut registry = NodeComponentRegistry::new();
    register_directional_light2d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("DirectionalLight2D").unwrap();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(Table::new())).unwrap();

    let light = world.get_component::<DirectionalLight2D>(entity).unwrap();
    assert_eq!(light.color, Vec3::ONE);
    assert_eq!(light.direction, Vec2::NEG_Y);
}

#[test]
fn point_light_enabled_rejects_integer() {
    let mut world = World::new();
    world.register_component::<PointLight2D>("PointLight2D");
    let mut registry = NodeComponentRegistry::new();
    register_point_light2d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("PointLight2D").unwrap();
    let mut table = Table::new();
    table.insert("Enabled".into(), Value::Integer(0));

    let result = (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(table));

    assert!(result.is_err());
    assert!(world.get_component::<PointLight2D>(entity).is_none());
}
