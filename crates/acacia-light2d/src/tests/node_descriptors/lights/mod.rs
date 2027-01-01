use super::*;
use acacia_binary::Value;
use acacia_ecs::World;
use acacia_node::NodeComponent;
use acacia_node::node_component::equivalence::{descriptor_id_report, value_report};

mod cookie;

/// The `DescriptorId` and every `FieldId` of `AmbientLight`, spelled out.
///
/// These UUIDs are a cross-process contract: baked node files and the managed
/// side address this component and its fields by them. They are the values the
/// hand-written descriptor produced before the derive replaced it, so any
/// change to the descriptor key, the field names or the field order that would
/// silently re-seed them fails here instead.
const AMBIENT_DESCRIPTOR_PIN: &str = "\
key acacia.render2d.AmbientLight
id 342a3ad3-1787-5d22-b7e6-07b1261045a1
field 0 ColorR
  id 1d26f7b9-cf50-5532-bf5f-0cb025ab6c83
field 1 ColorG
  id 226c5e41-6c09-5a51-b405-1444bd7cfef0
field 2 ColorB
  id db4b8b82-ff7e-5196-a3fb-c0811e917b94
field 3 Intensity
  id 04933212-f87c-547c-be2a-6b010f2df2d8
field 4 TargetSortLayers
  id bdc70586-464f-5b99-b14b-25777fcc73e0
";

/// The `DescriptorId` and every `FieldId` of `DirectionalLight2D`.
const DIRECTIONAL_DESCRIPTOR_PIN: &str = "\
key acacia.render2d.DirectionalLight2D
id cbff8a3d-9f06-5466-a88c-5a7f8e62e373
field 0 ColorR
  id 89a03b5b-a89e-5852-aadc-969d5dd76519
field 1 ColorG
  id 4fffb2b2-6c33-5066-92e5-e89af7b88a4d
field 2 ColorB
  id 5ea2f4d8-49e8-53c0-bb2e-ba25fdb4bbcf
field 3 Intensity
  id 8387cfa3-9a79-57f0-a57f-33b7529ba0c0
field 4 DirectionX
  id b08e0096-4108-55a1-842f-9d2f44ca8aff
field 5 DirectionY
  id dafc7482-e911-5a6c-a0e3-9fa3d4be25eb
field 6 TargetSortLayers
  id 55767c91-19e7-52e6-ab27-2d1d957bd4ae
";

/// The `DescriptorId` and every `FieldId` of `PointLight2D`.
const POINT_DESCRIPTOR_PIN: &str = "\
key acacia.render2d.PointLight2D
id 156fcc4d-5897-5156-9759-e55373ed490c
field 0 ColorR
  id fad716fb-97f8-5f6e-be8d-40e39500cc50
field 1 ColorG
  id b05feeaf-d1f8-52b0-ba0e-9b9a9256f83d
field 2 ColorB
  id 5ad7f862-b42e-5506-a38a-93220138dab3
field 3 Intensity
  id a9f67757-e9b8-55c2-b82c-915390ebb199
field 4 Radius
  id 05755e80-767e-559d-a8c7-90cba0eb5ac5
field 5 Falloff
  id 9552711d-74db-5cd6-b93c-4a4b821b5a16
field 6 FalloffBands
  id a6d0e074-5d49-5d76-b2d9-1de46d533ecd
field 7 Dither
  id 0251e0e1-5536-54d7-8854-7f16648e8b8e
field 8 CastsShadows
  id 5f425fd2-b6c8-5975-8a7a-18bec7f81b3d
field 9 ShadowStrength
  id 79d712b4-1944-5c1c-b995-b2bb9d00f65d
field 10 ShadowSoftness
  id c32e0091-38e8-5274-a557-6b31ae1893ac
field 11 TargetSortLayers
  id 4c3db4c2-3610-5297-9a5f-2001a1fe0c00
field 12 Cookie
  id d6185652-e48c-5936-b6d4-ad935b1c58cd
";

/// The `DescriptorId` and every `FieldId` of `SpotLight2D`.
const SPOT_DESCRIPTOR_PIN: &str = "\
key acacia.render2d.SpotLight2D
id efe20d58-e5fe-5ae6-a58d-91ba18813dcb
field 0 ColorR
  id 78906c27-a3e6-576b-ab94-a567960a1eeb
field 1 ColorG
  id 5d132ac2-fbed-5858-9e09-f558dcd1c258
field 2 ColorB
  id 4bef9bbe-c905-55da-b6bd-fcae5aafd3a4
field 3 Intensity
  id e1ed3f61-7bed-5a37-ac58-bcf54e0e5319
field 4 Radius
  id 18f9eb7e-80ea-5137-a8da-83bfd4f91277
field 5 Falloff
  id 81cce4f4-97e2-5f10-99e4-03e9b5b4449a
field 6 InnerAngle
  id 39fc5ccb-dc26-5a96-bb37-16605e529ef1
field 7 OuterAngle
  id f0b720fc-a875-532a-8a1e-f552b737ae13
field 8 FalloffBands
  id fb788cf9-9e76-536d-85d3-1afdd04172b8
field 9 Dither
  id 192a9817-ce2c-5791-88d1-c0f55e440dd6
field 10 CastsShadows
  id 7366012f-e656-5e89-b661-1a98374f5101
field 11 ShadowStrength
  id 86a45b42-44eb-54c4-9cbf-69f1830e301e
field 12 ShadowSoftness
  id ba79bb02-2f13-50e3-bf1e-e26b96125eec
field 13 TargetSortLayers
  id 5b2a9f10-84da-5df9-9ca2-0c2d61c083b9
field 14 Cookie
  id ff862cbe-cad1-5c92-ad7c-0432fa258994
";

/// The authored table a freshly added `AmbientLight` starts from.
const AMBIENT_DEFAULT_VALUE_PIN: &str = "\
table
  ColorB = float 1.0
  ColorG = float 1.0
  ColorR = float 1.0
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
  Intensity = float 1.0
";

/// The authored table a freshly added `PointLight2D` starts from.
const POINT_DEFAULT_VALUE_PIN: &str = "\
table
  CastsShadows = bool true
  ColorB = float 1.0
  ColorG = float 1.0
  ColorR = float 1.0
  Cookie = string \"\"
  Dither = float 0.0
  Falloff = float 1.0
  FalloffBands = int 0
  Intensity = float 1.0
  Radius = float 5.0
  ShadowSoftness = float 0.0
  ShadowStrength = float 1.0
";

#[test]
fn ambient_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_id_report(&AmbientLight::component_descriptor()),
        AMBIENT_DESCRIPTOR_PIN
    );
}

#[test]
fn directional_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_id_report(&DirectionalLight2D::component_descriptor()),
        DIRECTIONAL_DESCRIPTOR_PIN
    );
}

#[test]
fn point_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_id_report(&PointLight2D::component_descriptor()),
        POINT_DESCRIPTOR_PIN
    );
}

#[test]
fn spot_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_id_report(&SpotLight2D::component_descriptor()),
        SPOT_DESCRIPTOR_PIN
    );
}

#[test]
fn ambient_authored_default_is_unchanged() {
    assert_eq!(
        value_report(&AmbientLight::default_component_value()),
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
    world.register_component::<AmbientLight>("AmbientLight");
    let mut registry = NodeComponentRegistry::new();
    register_ambient_light_descriptor(&mut registry);

    let entity = world.spawn();
    world.add_component(
        entity,
        AmbientLight {
            color: Vector3::new(0.1, 0.2, 0.3),
            intensity: 0.4,
            target_sort_layers: vec![SortLayer::new(1), SortLayer::new(4)],
        },
    );

    let descriptor = registry.get_by_name("AmbientLight").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("AmbientLight is present");
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

    let light = world.get_component::<AmbientLight>(loaded).unwrap();
    assert_eq!(light.color, Vector3::new(0.1, 0.2, 0.3));
    assert_eq!(light.intensity, 0.4);
    assert_eq!(light.target_sort_layers, vec![SortLayer::new(1), SortLayer::new(4)]);
}

#[test]
fn directional_descriptor_round_trips() {
    let mut world = World::new();
    world.register_component::<DirectionalLight2D>("DirectionalLight2D");
    let mut registry = NodeComponentRegistry::new();
    register_directional_light_2d_descriptor(&mut registry);

    let entity = world.spawn();
    world.add_component(
        entity,
        DirectionalLight2D {
            color: Vector3::new(0.8, 0.9, 1.0),
            intensity: 0.5,
            direction: Vector2::new(1.0, 0.0),
            target_sort_layers: vec![SortLayer::new(2)],
        },
    );

    let descriptor = registry.get_by_name("DirectionalLight2D").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("DirectionalLight2D is present");
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

    let light = world.get_component::<DirectionalLight2D>(loaded).unwrap();
    assert_eq!(light.color, Vector3::new(0.8, 0.9, 1.0));
    assert_eq!(light.intensity, 0.5);
    assert_eq!(light.direction, Vector2::new(1.0, 0.0));
    assert_eq!(light.target_sort_layers, vec![SortLayer::new(2)]);
}

#[test]
fn point_descriptor_round_trips() {
    let mut world = World::new();
    world.register_component::<PointLight2D>("PointLight2D");
    let mut registry = NodeComponentRegistry::new();
    register_point_light_2d_descriptor(&mut registry);

    let entity = world.spawn();
    world.add_component(
        entity,
        PointLight2D {
            color: Vector3::new(1.0, 0.5, 0.25),
            intensity: 2.0,
            radius: 10.0,
            falloff: 2.0,
            falloff_bands: 4,
            dither: 0.75,
            casts_shadows: false,
            shadow_strength: 0.4,
            shadow_softness: 0.6,
            target_sort_layers: vec![SortLayer::new(0), SortLayer::new(3), SortLayer::new(255)],
            cookie: acacia_core::TextureRef::nil(),
        },
    );

    let descriptor = registry.get_by_name("PointLight2D").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("PointLight2D is present");
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

    let light = world.get_component::<PointLight2D>(loaded).unwrap();
    assert_eq!(light.color, Vector3::new(1.0, 0.5, 0.25));
    assert_eq!(light.intensity, 2.0);
    assert_eq!(light.radius, 10.0);
    assert_eq!(light.falloff, 2.0);
    assert_eq!(light.falloff_bands, 4);
    assert_eq!(light.dither, 0.75);
    assert!(!light.casts_shadows);
    assert_eq!(light.shadow_strength, 0.4);
    assert_eq!(light.shadow_softness, 0.6);
    assert_eq!(
        light.target_sort_layers,
        vec![SortLayer::new(0), SortLayer::new(3), SortLayer::new(255)]
    );
}

#[test]
fn point_light_absent_falloff_bands_dither_and_shadow_fields_decode_to_defaults() {
    let mut world = World::new();
    world.register_component::<PointLight2D>("PointLight2D");
    let mut registry = NodeComponentRegistry::new();
    register_point_light_2d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("PointLight2D").unwrap();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(Table::new())).unwrap();

    let light = world.get_component::<PointLight2D>(entity).unwrap();
    assert_eq!(light.falloff_bands, 0);
    assert_eq!(light.dither, 0.0);
    assert!(light.casts_shadows);
    assert_eq!(light.shadow_strength, 1.0);
    assert_eq!(light.shadow_softness, 0.0);
}

#[test]
fn point_light_legacy_table_without_shadow_keys_decodes_to_shadow_defaults() {
    let mut world = World::new();
    world.register_component::<PointLight2D>("PointLight2D");
    let mut registry = NodeComponentRegistry::new();
    register_point_light_2d_descriptor(&mut registry);

    let mut table = Table::new();
    table.insert("ColorR".into(), Value::Float(0.9));
    table.insert("ColorG".into(), Value::Float(0.8));
    table.insert("ColorB".into(), Value::Float(0.7));
    table.insert("Intensity".into(), Value::Float(2.5));
    table.insert("Radius".into(), Value::Float(12.0));
    table.insert("Falloff".into(), Value::Float(1.5));
    table.insert("FalloffBands".into(), Value::Integer(3));
    table.insert("Dither".into(), Value::Float(0.5));

    let entity = world.spawn();
    let descriptor = registry.get_by_name("PointLight2D").unwrap();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(table)).unwrap();

    let light = world.get_component::<PointLight2D>(entity).unwrap();
    assert_eq!(light.radius, 12.0);
    assert_eq!(light.falloff_bands, 3);
    assert!(light.casts_shadows);
    assert_eq!(light.shadow_strength, 1.0);
    assert_eq!(light.shadow_softness, 0.0);
}

/// A table carrying none of the group's keys decodes to white pointing down,
/// not to the channel type's own zero: an unauthored light still emits.
#[test]
fn absent_group_keys_decode_to_their_own_defaults() {
    let mut world = World::new();
    world.register_component::<DirectionalLight2D>("DirectionalLight2D");
    let mut registry = NodeComponentRegistry::new();
    register_directional_light_2d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("DirectionalLight2D").unwrap();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(Table::new())).unwrap();

    let light = world.get_component::<DirectionalLight2D>(entity).unwrap();
    assert_eq!(light.color, Vector3::ONE);
    assert_eq!(light.direction, -Vector2::UNIT_Y);
}

#[test]
fn point_light_rejects_invalid_intensity() {
    let mut world = World::new();
    world.register_component::<PointLight2D>("PointLight2D");
    let mut registry = NodeComponentRegistry::new();
    register_point_light_2d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("PointLight2D").unwrap();
    let mut table = Table::new();
    table.insert("Intensity".into(), Value::String("invalid".into()));

    let result = (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(table));

    assert!(result.is_err());
    assert!(world.get_component::<PointLight2D>(entity).is_none());
}

#[test]
fn spot_descriptor_round_trips_and_carries_angle_tooltips() {
    let descriptor = SpotLight2D::component_descriptor();
    for field_name in ["InnerAngle", "OuterAngle"] {
        let field = descriptor
            .fields
            .iter()
            .find(|field| field.name == field_name)
            .unwrap_or_else(|| panic!("SpotLight2D missing {field_name}"));
        let tooltip = field
            .attributes
            .iter()
            .find(|attr| attr.name == "Tooltip")
            .and_then(|attr| attr.arguments.get("text"))
            .and_then(|value| value.as_str())
            .unwrap_or_else(|| panic!("SpotLight2D.{field_name} must carry a Tooltip attribute"));
        assert!(
            tooltip.contains("facing axis") && tooltip.contains("PI/6") && tooltip.contains("60"),
            "SpotLight2D.{field_name} tooltip must explain half-angle from facing axis and PI/6 = 60 deg: {tooltip}"
        );
    }

    let mut world = World::new();
    world.register_component::<SpotLight2D>("SpotLight2D");
    let mut registry = NodeComponentRegistry::new();
    register_spot_light_2d_descriptor(&mut registry);

    let entity = world.spawn();
    world.add_component(
        entity,
        SpotLight2D {
            color: Vector3::new(0.25, 0.5, 1.0),
            intensity: 2.5,
            radius: 12.0,
            falloff: 1.5,
            inner_angle: 0.2,
            outer_angle: 0.8,
            falloff_bands: 3,
            dither: 0.5,
            casts_shadows: false,
            shadow_strength: 0.4,
            shadow_softness: 0.7,
            target_sort_layers: vec![SortLayer::new(5), SortLayer::new(9)],
            cookie: acacia_core::TextureRef::nil(),
        },
    );

    let reg = registry.get_by_name("SpotLight2D").unwrap();
    let value = (reg.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("SpotLight2D is present");
    let loaded = world.spawn();
    (reg.deserialize_fn)(&mut world, loaded, &value).unwrap();

    let light = world.get_component::<SpotLight2D>(loaded).unwrap();
    assert_eq!(light.color, Vector3::new(0.25, 0.5, 1.0));
    assert_eq!(light.intensity, 2.5);
    assert_eq!(light.radius, 12.0);
    assert_eq!(light.falloff, 1.5);
    assert_eq!(light.inner_angle, 0.2);
    assert_eq!(light.outer_angle, 0.8);
    assert_eq!(light.falloff_bands, 3);
    assert_eq!(light.dither, 0.5);
    assert!(!light.casts_shadows);
    assert_eq!(light.shadow_strength, 0.4);
    assert_eq!(light.shadow_softness, 0.7);
    assert_eq!(light.target_sort_layers, vec![SortLayer::new(5), SortLayer::new(9)]);
}

#[test]
fn spot_light_absent_fields_decode_to_defaults() {
    let mut world = World::new();
    world.register_component::<SpotLight2D>("SpotLight2D");
    let mut registry = NodeComponentRegistry::new();
    register_spot_light_2d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("SpotLight2D").unwrap();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(Table::new())).unwrap();

    assert_eq!(
        &*world.get_component::<SpotLight2D>(entity).unwrap(),
        &SpotLight2D::default()
    );
}

#[test]
fn target_sort_layers_omits_default_key_normalizes_and_rejects_bad_elements() {
    let mut world = World::new();
    world.register_component::<PointLight2D>("PointLight2D");
    let mut registry = NodeComponentRegistry::new();
    register_point_light_2d_descriptor(&mut registry);
    let descriptor = registry.get_by_name("PointLight2D").unwrap();

    let default_entity = world.spawn();
    world.add_component(default_entity, PointLight2D::default());
    let serialized = (descriptor.serialize_fn.as_ref().unwrap())(&world, default_entity)
        .unwrap()
        .expect("PointLight2D is present");
    assert!(
        serialized.as_table().unwrap().get("TargetSortLayers").is_none(),
        "empty TargetSortLayers must stay absent on save"
    );

    let mut table = Table::new();
    table.insert(
        "TargetSortLayers".into(),
        Value::Array(vec![Value::Integer(5), Value::Integer(1), Value::Integer(5)]),
    );
    let norm_entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, norm_entity, &Value::Table(table)).unwrap();
    assert_eq!(
        world
            .get_component::<PointLight2D>(norm_entity)
            .unwrap()
            .target_sort_layers(),
        &[SortLayer::new(1), SortLayer::new(5)]
    );

    for bad in [
        Value::Integer(3),
        Value::Array(vec![Value::Integer(-1)]),
        Value::Array(vec![Value::Integer(256)]),
        Value::Array(vec![Value::String("bad".into())]),
    ] {
        let mut bad_table = Table::new();
        bad_table.insert("TargetSortLayers".into(), bad);
        let bad_entity = world.spawn();
        assert!(
            (descriptor.deserialize_fn)(&mut world, bad_entity, &Value::Table(bad_table)).is_err(),
            "invalid TargetSortLayers must fail deserialization"
        );
    }
}
