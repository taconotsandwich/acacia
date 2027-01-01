use acacia_binary::{Table, Value};
use acacia_node::node_component::equivalence::{descriptor_id_report, value_report};
use acacia_node::{NodeComponent, NodeComponentRegistry};

use super::*;
use crate::ZoneOverrideRegistry;

/// The descriptor and field ids are a cross-process contract: node files and
/// the managed side address Zone3D and its fields by them.
const DESCRIPTOR_PIN: &str = r#"key acacia.zone.Zone3D
id b6f18baa-e65e-5f07-9767-af85b9f7b504
field 0 Shape
  id 22a91ac1-bafb-51fd-bb22-2755964bf763
field 1 Size
  id ef3a7eaa-94c1-5afa-afe9-98412a1e3c89
field 2 Radius
  id 8a816baf-f9bb-5f2b-a05b-bc90240f1e6e
field 3 HalfHeight
  id 06893d23-19ef-5fcb-95c8-4499d4deba95
field 4 Points
  id 9ab025ed-86b0-50c4-91e8-f757b7d1dee9
field 5 Priority
  id 207e90bf-29a8-510f-a68b-5c02b63797b0
field 6 BlendDistance
  id 041deab5-794e-558c-b9ad-3617cedbcef9
field 7 Falloff
  id 5c6cea75-37d0-5fd8-b329-df2ac05fef07
field 0 Falloff.keys
  id e382070e-6eb0-5a42-bfa5-36bfbf64ebc4
field 1 Falloff.interpolation
  id 0086222b-c6e5-5e77-a4dd-fb8472311022
field 2 Falloff.pre_extrapolation
  id ed9ab6a1-529a-5b90-9f7a-f42820ea3255
field 3 Falloff.post_extrapolation
  id cc00fe6c-1f80-5183-bb49-efed7c6c1fc0
field 8 Weight
  id 100e3b3c-2843-52b6-8eda-b64e52e122a0
field 9 Layers
  id 1032103a-167c-5ce8-a102-fe8cdb2cfad3
field 10 Profile
  id 5cf0a56a-487d-522e-81e3-a1b8a83e09e9
"#;

const DEFAULT_VALUE_PIN: &str = r#"table
  BlendDistance = float 0.0
  Layers = int 1
  Priority = int 0
  Profile = string "00000000-0000-0000-0000-000000000000"
  Shape = string "Global"
  Weight = float 1.0
"#;

fn assert_same(actual: &Zone3D, expected: &Zone3D) {
    assert_eq!(actual.shape, expected.shape);
    assert_eq!(actual.priority, expected.priority);
    assert_eq!(actual.blend_distance, expected.blend_distance);
    assert_eq!(actual.falloff, expected.falloff);
    assert_eq!(actual.weight, expected.weight);
    assert_eq!(actual.layers, expected.layers);
    assert_eq!(actual.profile.id(), expected.profile.id());
}

#[test]
fn zone3d_descriptor_pins_its_ids_keys_and_defaults() {
    assert_eq!(descriptor_id_report(&Zone3D::component_descriptor()), DESCRIPTOR_PIN);
    assert_eq!(value_report(&Zone3D::default_component_value()), DEFAULT_VALUE_PIN);
}

#[test]
fn the_authored_default_decodes_to_the_rust_default() {
    let decoded = Zone3D::decode_component(&Zone3D::default_component_value()).unwrap();
    assert_same(&decoded, &Zone3D::default());

    let empty = Zone3D::decode_component(&Value::Table(Table::new())).unwrap();
    assert_same(&empty, &Zone3D::default());
}

#[test]
fn zone3d_round_trips_all_shapes_through_node_encoding() {
    let shapes = [
        ZoneShape3D::Global,
        ZoneShape3D::Box {
            size: Vector3::new(1.5, 2.0, 3.25),
        },
        ZoneShape3D::Sphere { radius: 4.5 },
        ZoneShape3D::Capsule {
            radius: 1.25,
            half_height: 2.5,
        },
        ZoneShape3D::Cylinder {
            radius: 2.0,
            half_height: 1.75,
        },
        ZoneShape3D::ConvexHull {
            points: vec![
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(0.0, 1.0, 0.0),
                Vector3::new(0.0, 0.0, 1.0),
            ],
        },
    ];
    for shape in shapes {
        let zone = Zone3D {
            shape,
            priority: -3,
            blend_distance: 2.5,
            falloff: Some(Curve::from_pairs([(0.0, 1.0), (0.25, 0.5), (1.0, 0.0)]).unwrap()),
            weight: 0.75,
            layers: 0b101,
            profile: Handle::new(AssetId::new()),
        };

        let decoded = Zone3D::decode_component(&zone.encode_component()).unwrap();
        assert_same(&decoded, &zone);
    }
}

#[test]
fn an_unknown_shape_is_rejected() {
    let mut table = Table::new();
    table.insert("Shape".to_string(), Value::String("Cone".to_string()));

    let error = Zone3D::decode_component(&Value::Table(table)).unwrap_err();
    assert!(
        error.to_string().contains("field 'Shape' has invalid value 'Cone'"),
        "{error}"
    );
}

#[test]
fn install_registers_the_descriptor_and_the_override_registry() {
    let mut world = World::new();
    world.insert_resource(NodeComponentRegistry::new());
    install_zones(&mut world);

    let registry = world.get_resource::<NodeComponentRegistry>().unwrap();
    assert!(registry.get_by_name(Zone3D::COMPONENT_NAME).is_some());
    drop(registry);
    assert!(world.get_resource::<ZoneOverrideRegistry>().is_some());
}
