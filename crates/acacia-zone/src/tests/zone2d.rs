use acacia_binary::{Table, Value};
use acacia_ecs::GlobalTransform2D;
use acacia_node::node_component::equivalence::{descriptor_report, value_report};
use acacia_node::{NodeComponent, NodeComponentRegistry, NodeError};
use glam::Vec2;

use super::*;
use crate::{Zone2D, ZoneShape2D};

/// The descriptor and field ids are a cross-process contract: node files,
/// the inspector and the managed side address Zone2D and its fields by them.
const DESCRIPTOR_PIN: &str = r#"component Zone2D
key acacia.zone.Zone2D
id 743dc89d-1d4c-51a4-b524-1270a65f1dff
display Zone2D
category Core
classification ComponentClassification { authoring: true, runtime_only: false, hidden: false, serializable: true, script_visible: true }
dimension Requires2D
required 0
layout_hash None
field 0 Shape
  id 5537aa76-f2bb-5ac9-b402-c037c1c127a8
  type Enum { variants: ["Global", "Rect", "Circle"] }
  display Shape
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 1 RectSizeX
  id 7db65bad-9e8f-5821-abfc-8dbcaeeb7b01
  type F32
  display Rect Size X
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 2 RectSizeY
  id 949bd787-ddf7-59f5-9ea0-a4f60dfc45bd
  type F32
  display Rect Size Y
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 3 CircleRadius
  id a84924ff-6994-5ef3-99ee-db643cc3ebca
  type F32
  display Circle Radius
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 4 Priority
  id 58434aad-0542-57a7-b30f-28add8ea1da9
  type I32
  display Priority
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 5 BlendDistance
  id 4f2d3287-c8da-56a0-a3e8-fdd1d79c15f9
  type F32
  display Blend Distance
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 6 Weight
  id b98ab5cc-4e6d-5924-91e6-fee2f3790072
  type F32
  display Weight
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 7 Layers
  id 8bce9a3f-f9d9-5752-87a7-560d5348a2a2
  type U32
  display Layers
  default None
  attributes [FieldAttribute { name: "ZoneLayers", arguments: Null }]
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 8 Profile
  id d8d648be-1292-599e-9928-c882c2a33559
  type AssetRef { asset_type: Some(DescriptorRef { id: DescriptorId(40329a93), key: DescriptorKey("acacia.zone.zoneprofile") }) }
  display Profile
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
"#;

const DEFAULT_VALUE_PIN: &str = r#"table
  BlendDistance = float 0.0
  CircleRadius = float 0.5
  Layers = int 1
  Priority = int 0
  Profile = string "00000000-0000-0000-0000-000000000000"
  RectSizeX = float 1.0
  RectSizeY = float 1.0
  Shape = string "Global"
  Weight = float 1.0
"#;

fn zone_2d(shape: ZoneShape2D, density: f32) -> Zone2D {
    Zone2D {
        shape,
        profile: loaded(ZoneProfile::new().with(fog(density))),
        ..Zone2D::default()
    }
}

fn global_2d(density: f32) -> Zone2D {
    zone_2d(ZoneShape2D::Global, density)
}

fn rect(size: Vec2, blend_distance: f32, density: f32) -> Zone2D {
    Zone2D {
        rect_size: size,
        blend_distance,
        ..zone_2d(ZoneShape2D::Rect, density)
    }
}

fn circle(radius: f32, blend_distance: f32, density: f32) -> Zone2D {
    Zone2D {
        circle_radius: radius,
        blend_distance,
        ..zone_2d(ZoneShape2D::Circle, density)
    }
}

fn at(position: Vec2) -> GlobalTransform2D {
    GlobalTransform2D {
        position,
        ..GlobalTransform2D::identity()
    }
}

/// Spawn `zone` placed by `transform`, or unplaced when `None`.
fn spawn_2d(world: &mut World, zone: Zone2D, transform: Option<GlobalTransform2D>) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, zone);
    if let Some(transform) = transform {
        world.add_component(entity, transform);
    }
    entity
}

fn density_at_2d(world: &World, point: Vec2) -> f32 {
    Zones::evaluate_2d(world, point, u32::MAX, base())
        .density
        .value
}

fn assert_same(actual: &Zone2D, expected: &Zone2D) {
    assert_eq!(actual.shape, expected.shape);
    assert_eq!(actual.rect_size, expected.rect_size);
    assert_eq!(actual.circle_radius, expected.circle_radius);
    assert_eq!(actual.priority, expected.priority);
    assert_eq!(actual.blend_distance, expected.blend_distance);
    assert_eq!(actual.weight, expected.weight);
    assert_eq!(actual.layers, expected.layers);
    assert_eq!(actual.profile.id(), expected.profile.id());
}

fn node_world() -> World {
    let mut world = World::new();
    world.insert_resource(NodeComponentRegistry::new());
    install(&mut world);
    world
}

#[test]
fn a_global_2d_zone_applies_everywhere() {
    let mut world = world();
    spawn_2d(&mut world, global_2d(1.0), None);

    assert_eq!(density_at_2d(&world, Vec2::ZERO), 1.0);
    assert_eq!(density_at_2d(&world, Vec2::new(1.0e4, -3.0)), 1.0);
}

#[test]
fn a_rect_zone_applies_inside_and_not_outside() {
    let mut world = world();
    spawn_2d(
        &mut world,
        rect(Vec2::splat(2.0), 0.0, 1.0),
        Some(at(Vec2::new(10.0, 0.0))),
    );

    assert_eq!(density_at_2d(&world, Vec2::new(10.5, 0.9)), 1.0);
    assert_eq!(
        density_at_2d(&world, Vec2::new(11.0, 0.0)),
        1.0,
        "on the edge"
    );
    assert_eq!(density_at_2d(&world, Vec2::new(11.5, 0.0)), 0.0);
    assert_eq!(density_at_2d(&world, Vec2::ZERO), 0.0);
}

#[test]
fn a_rect_zone_follows_rotation_and_scale() {
    let mut world = world();
    spawn_2d(
        &mut world,
        rect(Vec2::new(4.0, 1.0), 0.0, 1.0),
        Some(GlobalTransform2D {
            position: Vec2::ZERO,
            rotation: std::f32::consts::FRAC_PI_2,
            scale: Vec2::new(1.0, 3.0),
        }),
    );

    // A quarter turn lays the long local X axis along world Y, and the local
    // Y scale of 3 makes the rect 3 wide along world X.
    assert_eq!(density_at_2d(&world, Vec2::new(0.0, 1.9)), 1.0);
    assert_eq!(density_at_2d(&world, Vec2::new(1.4, 0.0)), 1.0);
    assert_eq!(density_at_2d(&world, Vec2::new(0.0, 2.1)), 0.0);
    assert_eq!(density_at_2d(&world, Vec2::new(1.6, 0.0)), 0.0);
}

#[test]
fn a_circle_zone_applies_inside_and_not_outside_scaled_by_the_larger_axis() {
    let mut world = world();
    spawn_2d(
        &mut world,
        circle(1.0, 0.0, 1.0),
        Some(GlobalTransform2D {
            scale: Vec2::new(1.0, 2.0),
            ..at(Vec2::new(0.0, 10.0))
        }),
    );

    assert_eq!(density_at_2d(&world, Vec2::new(0.0, 10.0)), 1.0);
    assert_eq!(density_at_2d(&world, Vec2::new(1.9, 10.0)), 1.0);
    assert_eq!(density_at_2d(&world, Vec2::new(2.1, 10.0)), 0.0);
    assert_eq!(density_at_2d(&world, Vec2::ZERO), 0.0);
}

#[test]
fn a_2d_blend_distance_fades_the_zone_out_to_its_edge() {
    let mut world = world();
    spawn_2d(&mut world, circle(1.0, 2.0, 1.0), Some(at(Vec2::ZERO)));

    assert_eq!(
        density_at_2d(&world, Vec2::new(1.0, 0.0)),
        1.0,
        "shape edge"
    );
    assert_eq!(density_at_2d(&world, Vec2::new(2.0, 0.0)), 0.5, "halfway");
    assert_eq!(
        density_at_2d(&world, Vec2::new(3.0, 0.0)),
        0.0,
        "blend edge"
    );
}

#[test]
fn a_rect_blend_measures_distance_to_the_nearest_point_of_the_rect() {
    let mut world = world();
    spawn_2d(
        &mut world,
        rect(Vec2::splat(2.0), 1.0, 1.0),
        Some(at(Vec2::ZERO)),
    );

    assert_eq!(density_at_2d(&world, Vec2::new(1.5, 0.0)), 0.5);
    assert_eq!(density_at_2d(&world, Vec2::new(0.0, -1.25)), 0.75);
    // Past a corner the distance is diagonal: sqrt(2) is beyond the blend.
    assert_eq!(density_at_2d(&world, Vec2::new(2.0, 2.0)), 0.0);
}

#[test]
fn zone2d_priority_weight_layers_and_enablement_work_as_for_zone3d() {
    let mut world = world();
    spawn_2d(
        &mut world,
        rect(Vec2::splat(2.0), 0.0, 0.25),
        Some(at(Vec2::ZERO)),
    );
    spawn_2d(&mut world, global_2d(0.875), None);
    assert_eq!(
        density_at_2d(&world, Vec2::ZERO),
        0.25,
        "a priority tie applies the global zone first"
    );

    let top = spawn_2d(
        &mut world,
        Zone2D {
            priority: 1,
            weight: 0.5,
            layers: 0b10,
            ..global_2d(0.75)
        },
        None,
    );
    assert_eq!(density_at_2d(&world, Vec2::ZERO), 0.5, "half weight on top");
    assert_eq!(
        Zones::evaluate_2d(&world, Vec2::ZERO, 0b01, base())
            .density
            .value,
        0.25,
        "a query on other layers skips the zone"
    );

    world.set_component_enabled::<Zone2D>(top, false);
    assert_eq!(density_at_2d(&world, Vec2::ZERO), 0.25, "disabled zone");
    world.set_component_enabled::<Zone2D>(top, true);
    world.set_active(top, false);
    assert_eq!(density_at_2d(&world, Vec2::ZERO), 0.25, "inactive node");
}

#[test]
fn a_shaped_2d_zone_without_a_transform_is_skipped() {
    let mut world = world();
    spawn_2d(&mut world, circle(100.0, 0.0, 0.5), None);
    spawn_2d(&mut world, rect(Vec2::splat(100.0), 0.0, 0.5), None);

    assert_eq!(density_at_2d(&world, Vec2::ZERO), 0.0);
}

#[test]
fn a_2d_point_sees_only_2d_zones_and_a_3d_point_only_3d_zones() {
    let mut world = world();
    spawn_2d(&mut world, global_2d(0.25), None);
    spawn(&mut world, global(0.75), None);

    assert_eq!(density_at_2d(&world, Vec2::ZERO), 0.25);
    assert_eq!(density_at(&world, Vec3::ZERO), 0.75);
}

#[test]
fn zone2d_descriptor_pins_its_ids_keys_and_defaults() {
    assert_eq!(
        descriptor_report(&Zone2D::component_descriptor()),
        DESCRIPTOR_PIN
    );
    assert_eq!(
        value_report(&Zone2D::default_component_value()),
        DEFAULT_VALUE_PIN
    );
}

#[test]
fn the_inspector_adds_a_zone2d_at_its_authored_default_on_2d_nodes() {
    let world = node_world();
    let registry = world.resource::<NodeComponentRegistry>();
    let registration = registry.get_by_name(Zone2D::COMPONENT_NAME).unwrap();

    assert_eq!(
        registration.component_descriptor.dimension,
        acacia_api_desc::ComponentDimension::Requires2D
    );
    let added = (registration.default_fn.as_ref().unwrap())().unwrap();
    assert_eq!(value_report(&added), DEFAULT_VALUE_PIN);
    assert_same(
        &Zone2D::decode_component(&added).unwrap(),
        &Zone2D::default(),
    );

    let empty = Zone2D::decode_component(&Value::Table(Table::new())).unwrap();
    assert_same(&empty, &Zone2D::default());
}

#[test]
fn zone2d_saves_and_loads_through_its_node_registration() {
    let zone = Zone2D {
        shape: ZoneShape2D::Circle,
        rect_size: Vec2::new(1.5, 3.25),
        circle_radius: 4.5,
        priority: -3,
        blend_distance: 2.5,
        weight: 0.75,
        layers: 0b101,
        profile: Handle::new(AssetId::new()),
    };
    let mut source = node_world();
    let saved_entity = spawn_2d(&mut source, zone.clone(), None);
    let (serialize, deserialize) = {
        let registry = source.resource::<NodeComponentRegistry>();
        let registration = registry.get_by_name(Zone2D::COMPONENT_NAME).unwrap();
        (
            registration.serialize_fn.clone().unwrap(),
            registration.deserialize_fn.clone(),
        )
    };
    let saved = serialize(&source, saved_entity)
        .unwrap()
        .expect("the entity has a Zone2D");

    let mut target = node_world();
    let loaded_entity = target.spawn();
    deserialize(&mut target, loaded_entity, &saved).unwrap();
    assert_same(
        &target.get_component::<Zone2D>(loaded_entity).unwrap(),
        &zone,
    );
}

#[test]
fn each_dimension_rejects_the_other_dimensions_shapes() {
    let shape = |name: &str| {
        let mut table = Table::new();
        table.insert("Shape".to_string(), Value::String(name.to_string()));
        Value::Table(table)
    };
    let rejected = |error: NodeError, name: &str| {
        assert!(
            error
                .to_string()
                .contains(&format!("field 'Shape' has invalid value '{name}'")),
            "{error}"
        );
    };

    for name in ["Box", "Sphere"] {
        rejected(Zone2D::decode_component(&shape(name)).unwrap_err(), name);
    }
    for name in ["Rect", "Circle"] {
        rejected(Zone3D::decode_component(&shape(name)).unwrap_err(), name);
    }
}

#[test]
fn install_registers_both_zone_descriptors() {
    let world = node_world();
    let registry = world.resource::<NodeComponentRegistry>();

    assert!(registry.get_by_name(Zone2D::COMPONENT_NAME).is_some());
    assert!(registry.get_by_name(Zone3D::COMPONENT_NAME).is_some());
}
