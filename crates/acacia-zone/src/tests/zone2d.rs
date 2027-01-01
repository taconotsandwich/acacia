use acacia_binary::{Table, Value};
use acacia_core::Vector2;
use acacia_core::engine::ToScript;
use acacia_ecs::WorldTransform2D;
use acacia_node::node_component::equivalence::{descriptor_id_report, value_report};
use acacia_node::{NodeComponent, NodeComponentRegistry, NodeError};
use glam::Vec2;

use super::*;
use crate::{Zone2D, ZoneShape2D};

/// The descriptor and field ids are a cross-process contract: node files,
/// the inspector and the managed side address Zone2D and its fields by them.
const DESCRIPTOR_PIN: &str = r#"key acacia.zone.Zone2D
id 743dc89d-1d4c-51a4-b524-1270a65f1dff
field 0 Shape
  id 5537aa76-f2bb-5ac9-b402-c037c1c127a8
field 1 Size
  id bb5f8539-f801-5be7-845a-02d35255bb83
field 2 Radius
  id e501a0f6-8cbd-5153-9435-18153bb30f0c
field 3 HalfHeight
  id 87e8bbbf-f5ad-54ad-97a0-8d23e59a000e
field 4 Points
  id 7239b7f8-b21f-5096-a854-dce0239f31b9
field 5 Priority
  id 58434aad-0542-57a7-b30f-28add8ea1da9
field 6 BlendDistance
  id 4f2d3287-c8da-56a0-a3e8-fdd1d79c15f9
field 7 Falloff
  id 2917e752-c7b9-5fa6-b22c-a4b521ee46f6
field 0 Falloff.keys
  id b6d16d2f-2407-58b5-b88b-8398de47a6cc
field 1 Falloff.interpolation
  id eca109e0-63a8-53ad-a3d2-45b513f5d39c
field 2 Falloff.pre_extrapolation
  id 471723fc-7101-52c0-bacc-b6d6e4837e46
field 3 Falloff.post_extrapolation
  id 2fcab76a-6673-54a0-9161-81f0e6bbdc27
field 8 Weight
  id b98ab5cc-4e6d-5924-91e6-fee2f3790072
field 9 Layers
  id 8bce9a3f-f9d9-5752-87a7-560d5348a2a2
field 10 Profile
  id d8d648be-1292-599e-9928-c882c2a33559
"#;

const DEFAULT_VALUE_PIN: &str = r#"table
  BlendDistance = float 0.0
  Layers = int 1
  Priority = int 0
  Profile = string "00000000-0000-0000-0000-000000000000"
  Shape = string "Global"
  Weight = float 1.0
"#;

fn zone_2d(shape: ZoneShape2D, density: f32) -> Zone2D {
    Zone2D {
        shape,
        profile: loaded(profile(fog(density))),
        ..Zone2D::default()
    }
}

fn global_2d(density: f32) -> Zone2D {
    zone_2d(ZoneShape2D::Global, density)
}

fn rect(size: Vec2, blend_distance: f32, density: f32) -> Zone2D {
    Zone2D {
        blend_distance,
        ..zone_2d(ZoneShape2D::Rect { size: size.to_script() }, density)
    }
}

fn circle(radius: f32, blend_distance: f32, density: f32) -> Zone2D {
    Zone2D {
        blend_distance,
        ..zone_2d(ZoneShape2D::Circle { radius }, density)
    }
}

fn at(position: Vec2) -> WorldTransform2D {
    acacia_ecs::engine::world_transform_2d(position, 0.0, glam::Vec2::ONE)
}

/// Spawn `zone` placed by `transform`, or unplaced when `None`.
fn spawn_2d(world: &mut World, zone: Zone2D, transform: Option<WorldTransform2D>) -> Entity {
    bind_profile(world, &zone.profile);
    let entity = world.spawn();
    world.add_component(entity, zone);
    if let Some(transform) = transform {
        world.add_component(entity, transform);
    }
    entity
}

fn density_at_2d(world: &mut World, point: Vec2) -> f32 {
    prepare_zones(world);
    let registry = world.resource::<ZoneOverrideRegistry>().clone();
    let fog_type = binding::<Fog>(&registry);
    evaluate_zones_2d(world, point, ZoneLayerMask::ALL, &fog_type, base())
        .unwrap()
        .density
        .value
}

fn assert_same(actual: &Zone2D, expected: &Zone2D) {
    assert_eq!(actual.shape, expected.shape);
    assert_eq!(actual.priority, expected.priority);
    assert_eq!(actual.blend_distance, expected.blend_distance);
    assert_eq!(actual.falloff, expected.falloff);
    assert_eq!(actual.weight, expected.weight);
    assert_eq!(actual.layers, expected.layers);
    assert_eq!(actual.profile.id(), expected.profile.id());
}

fn node_world() -> World {
    let mut world = World::new();
    world.insert_resource(NodeComponentRegistry::new());
    install_zones(&mut world);
    world
}

#[test]
fn a_global_2d_zone_applies_everywhere() {
    let mut world = world();
    spawn_2d(&mut world, global_2d(1.0), None);

    assert_eq!(density_at_2d(&mut world, Vec2::ZERO), 1.0);
    assert_eq!(density_at_2d(&mut world, Vec2::new(1.0e4, -3.0)), 1.0);
}

#[test]
fn a_rect_zone_applies_inside_and_not_outside() {
    let mut world = world();
    spawn_2d(
        &mut world,
        rect(Vec2::splat(2.0), 0.0, 1.0),
        Some(at(Vec2::new(10.0, 0.0))),
    );

    assert_eq!(density_at_2d(&mut world, Vec2::new(10.5, 0.9)), 1.0);
    assert_eq!(density_at_2d(&mut world, Vec2::new(11.0, 0.0)), 1.0, "on the edge");
    assert_eq!(density_at_2d(&mut world, Vec2::new(11.5, 0.0)), 0.0);
    assert_eq!(density_at_2d(&mut world, Vec2::ZERO), 0.0);
}

#[test]
fn a_rect_zone_follows_rotation_and_scale() {
    let mut world = world();
    spawn_2d(
        &mut world,
        rect(Vec2::new(4.0, 1.0), 0.0, 1.0),
        Some(acacia_ecs::engine::world_transform_2d(
            Vec2::ZERO,
            std::f32::consts::FRAC_PI_2,
            Vec2::new(1.0, 3.0),
        )),
    );

    // A quarter turn lays the long local X axis along world Y, and the local
    // Y scale of 3 makes the rect 3 wide along world X.
    assert_eq!(density_at_2d(&mut world, Vec2::new(0.0, 1.9)), 1.0);
    assert_eq!(density_at_2d(&mut world, Vec2::new(1.4, 0.0)), 1.0);
    assert_eq!(density_at_2d(&mut world, Vec2::new(0.0, 2.1)), 0.0);
    assert_eq!(density_at_2d(&mut world, Vec2::new(1.6, 0.0)), 0.0);
}

#[test]
fn a_circle_zone_applies_inside_and_not_outside_scaled_by_the_larger_axis() {
    let mut world = world();
    spawn_2d(
        &mut world,
        circle(1.0, 0.0, 1.0),
        Some(acacia_ecs::engine::world_transform_2d(
            Vec2::new(0.0, 10.0),
            0.0,
            Vec2::new(1.0, 2.0),
        )),
    );

    assert_eq!(density_at_2d(&mut world, Vec2::new(0.0, 10.0)), 1.0);
    assert_eq!(density_at_2d(&mut world, Vec2::new(1.9, 10.0)), 1.0);
    assert_eq!(density_at_2d(&mut world, Vec2::new(2.1, 10.0)), 0.0);
    assert_eq!(density_at_2d(&mut world, Vec2::ZERO), 0.0);
}

#[test]
fn a_2d_blend_distance_fades_the_zone_out_to_its_edge() {
    let mut world = world();
    spawn_2d(&mut world, circle(1.0, 2.0, 1.0), Some(at(Vec2::ZERO)));

    assert_eq!(density_at_2d(&mut world, Vec2::new(1.0, 0.0)), 1.0, "shape edge");
    assert_eq!(density_at_2d(&mut world, Vec2::new(2.0, 0.0)), 0.5, "halfway");
    assert_eq!(density_at_2d(&mut world, Vec2::new(3.0, 0.0)), 0.0, "blend edge");
}

#[test]
fn a_rect_blend_measures_distance_to_the_nearest_point_of_the_rect() {
    let mut world = world();
    spawn_2d(&mut world, rect(Vec2::splat(2.0), 1.0, 1.0), Some(at(Vec2::ZERO)));

    assert_eq!(density_at_2d(&mut world, Vec2::new(1.5, 0.0)), 0.5);
    assert_eq!(density_at_2d(&mut world, Vec2::new(0.0, -1.25)), 0.75);
    // Past a corner the distance is diagonal: sqrt(2) is beyond the blend.
    assert_eq!(density_at_2d(&mut world, Vec2::new(2.0, 2.0)), 0.0);
}

#[test]
fn zone2d_priority_weight_layers_and_enablement_work_as_for_zone3d() {
    let mut world = world();
    spawn_2d(&mut world, rect(Vec2::splat(2.0), 0.0, 0.25), Some(at(Vec2::ZERO)));
    spawn_2d(&mut world, global_2d(0.875), None);
    assert_eq!(
        density_at_2d(&mut world, Vec2::ZERO),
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
    assert_eq!(density_at_2d(&mut world, Vec2::ZERO), 0.5, "half weight on top");
    prepare_zones(&mut world);
    let registry = world.resource::<ZoneOverrideRegistry>().clone();
    let fog_type = binding::<Fog>(&registry);
    assert_eq!(
        evaluate_zones_2d(&world, Vec2::ZERO, ZoneLayerMask::new(0b01), &fog_type, base())
            .unwrap()
            .density
            .value,
        0.25,
        "a query on other layers skips the zone"
    );

    world.set_component_enabled::<Zone2D>(top, false);
    assert_eq!(density_at_2d(&mut world, Vec2::ZERO), 0.25, "disabled zone");
    world.set_component_enabled::<Zone2D>(top, true);
    world.set_active(top, false);
    assert_eq!(density_at_2d(&mut world, Vec2::ZERO), 0.25, "inactive node");
}

#[test]
fn a_shaped_2d_zone_without_a_transform_is_skipped() {
    let mut world = world();
    spawn_2d(&mut world, circle(100.0, 0.0, 0.5), None);
    spawn_2d(&mut world, rect(Vec2::splat(100.0), 0.0, 0.5), None);

    assert_eq!(density_at_2d(&mut world, Vec2::ZERO), 0.0);
}

#[test]
fn a_2d_point_sees_only_2d_zones_and_a_3d_point_only_3d_zones() {
    let mut world = world();
    spawn_2d(&mut world, global_2d(0.25), None);
    spawn(&mut world, global(0.75), None);

    assert_eq!(density_at_2d(&mut world, Vec2::ZERO), 0.25);
    assert_eq!(density_at(&mut world, Vec3::ZERO), 0.75);
}

#[test]
fn zone2d_descriptor_pins_its_ids_keys_and_defaults() {
    assert_eq!(descriptor_id_report(&Zone2D::component_descriptor()), DESCRIPTOR_PIN);
    assert_eq!(value_report(&Zone2D::default_component_value()), DEFAULT_VALUE_PIN);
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
    assert_same(&Zone2D::decode_component(&added).unwrap(), &Zone2D::default());

    let empty = Zone2D::decode_component(&Value::Table(Table::new())).unwrap();
    assert_same(&empty, &Zone2D::default());
}

#[test]
fn zone2d_saves_and_loads_through_its_node_registration() {
    let shapes = [
        ZoneShape2D::Global,
        ZoneShape2D::Rect {
            size: Vector2::new(1.5, 3.25),
        },
        ZoneShape2D::Circle { radius: 4.5 },
        ZoneShape2D::Capsule {
            radius: 1.25,
            half_height: 2.0,
        },
        ZoneShape2D::Polygon {
            points: vec![Vector2::new(0.0, 0.0), Vector2::new(2.0, 0.0), Vector2::new(1.0, 2.0)],
        },
    ];
    for shape in shapes {
        let zone = Zone2D {
            shape,
            priority: -3,
            blend_distance: 2.5,
            falloff: Some(Curve::from_pairs([(0.0, 1.0), (0.25, 0.5), (1.0, 0.0)]).unwrap()),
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
        assert_same(&target.get_component::<Zone2D>(loaded_entity).unwrap(), &zone);
    }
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

    for name in ["Box", "Sphere", "Cylinder", "ConvexHull"] {
        rejected(Zone2D::decode_component(&shape(name)).unwrap_err(), name);
    }
    for name in ["Rect", "Circle", "Polygon"] {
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

#[test]
fn the_zones_resource_queries_and_evaluates_the_committed_2d_snapshot() {
    let mut world = world();
    spawn_2d(&mut world, circle(1.0, 0.0, 0.5), Some(at(Vec2::new(5.0, 0.0))));
    prepare_zones(&mut world);
    let fog_type = binding::<Fog>(&world.resource::<ZoneOverrideRegistry>());
    let zones = world.resource::<Zones>();
    let inside = Vec2::new(5.0, 0.0);

    let query = zones.query_2d(inside.to_script(), ZoneLayerMask::DEFAULT).unwrap();
    assert_eq!(query.point(), inside.to_script());
    assert_eq!(query.layers(), ZoneLayerMask::DEFAULT);
    assert_eq!(query.contributions(&fog_type, None).unwrap().len(), 1);
    assert_eq!(query, query_zones_2d(&world, inside, ZoneLayerMask::DEFAULT).unwrap());

    let fogged = zones
        .evaluate_2d(inside.to_script(), ZoneLayerMask::DEFAULT, &fog_type, base())
        .unwrap();
    assert_eq!(fogged.density.value, 0.5);
    assert!(fogged.enabled.value);
    assert_eq!(
        zones
            .evaluate_2d(inside.to_script(), ZoneLayerMask::NONE, &fog_type, base())
            .unwrap(),
        base()
    );
    assert_eq!(
        zones
            .evaluate_2d(Vector2::ZERO, ZoneLayerMask::ALL, &fog_type, base())
            .unwrap(),
        base()
    );
}

#[test]
fn a_2d_query_lists_the_zones_it_hits_in_resolution_order() {
    let mut world = world();
    let near_zone = Zone2D {
        priority: 3,
        ..circle(1.0, 2.0, 0.5)
    };
    let near_profile = AssetRef::new(near_zone.profile.id());
    let near = spawn_2d(&mut world, near_zone, Some(at(Vec2::ZERO)));
    let low = spawn_2d(
        &mut world,
        Zone2D {
            priority: -4,
            weight: 0.25,
            ..global_2d(1.0)
        },
        None,
    );
    spawn_2d(&mut world, circle(1.0, 0.0, 1.0), Some(at(Vec2::new(50.0, 0.0))));
    prepare_zones(&mut world);

    let query = query_zones_2d(&world, Vec2::new(2.0, 0.0), ZoneLayerMask::ALL).unwrap();
    let hits: Vec<ZoneHit> = query.hits().collect();
    assert_eq!(query.hits().len(), 2);
    assert_eq!(
        hits.iter()
            .map(|hit| (hit.source, hit.priority, hit.is_global, hit.factor))
            .collect::<Vec<_>>(),
        [(low, -4, true, 0.25), (near, 3, false, 0.5)]
    );
    assert_eq!(hits[1].profile, near_profile);

    let mut out = vec![hits[0]];
    assert_eq!(query.hits_into(&mut out), 2);
    assert_eq!(&out[1..], &hits[..]);

    let shared = crate::ZoneQuery::Query2D(query.clone());
    assert_eq!(shared.hits().collect::<Vec<_>>(), hits);
    let mut shared_out = Vec::new();
    assert_eq!(shared.hits_into(&mut shared_out), 2);
    assert_eq!(shared_out, hits);
}

#[test]
fn a_2d_zone_weight_set_in_place_reaches_the_next_evaluation() {
    let mut world = world();
    let zone = spawn_2d(&mut world, global_2d(1.0), None);
    assert_eq!(density_at_2d(&mut world, Vec2::ZERO), 1.0);

    world.get_component_mut::<Zone2D>(zone).unwrap().weight = 0.25;
    assert_eq!(density_at_2d(&mut world, Vec2::ZERO), 0.25);
}

#[test]
fn a_2d_zone_whose_world_transform_is_written_is_found_where_it_moved() {
    let mut world = world();
    let zone = spawn_2d(&mut world, rect(Vec2::splat(2.0), 0.0, 1.0), Some(at(Vec2::ZERO)));
    assert_eq!(density_at_2d(&mut world, Vec2::ZERO), 1.0);

    *world.get_component_mut::<WorldTransform2D>(zone).unwrap() = at(Vec2::new(10.0, 0.0));
    assert_eq!(density_at_2d(&mut world, Vec2::ZERO), 0.0);
    assert_eq!(density_at_2d(&mut world, Vec2::new(10.0, 0.0)), 1.0);
}
