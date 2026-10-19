use acacia_binary::{Table, Value};
use acacia_node::node_component::equivalence::{descriptor_report, value_report};
use acacia_node::{NodeComponent, NodeComponentRegistry};

use super::*;
use crate::ZoneOverrideRegistry;

/// The descriptor and field ids are a cross-process contract: node files and
/// the managed side address Zone3D and its fields by them.
const DESCRIPTOR_PIN: &str = r#"component Zone3D
key acacia.zone.Zone3D
id b6f18baa-e65e-5f07-9767-af85b9f7b504
display Zone3D
category Core
classification ComponentClassification { authoring: true, runtime_only: false, hidden: false, serializable: true, script_visible: true }
dimension Requires3D
required 0
layout_hash None
field 0 Shape
  id 22a91ac1-bafb-51fd-bb22-2755964bf763
  type Enum { variants: ["Global", "Box", "Sphere"] }
  display Shape
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 1 BoxSizeX
  id 345457e5-9349-59a8-8a2c-0454640502ac
  type F32
  display Box Size X
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 2 BoxSizeY
  id 0e228bc4-9235-510b-8e8a-f3052dc4ce18
  type F32
  display Box Size Y
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 3 BoxSizeZ
  id 8b4f0586-949b-56c3-9299-e653730e91f9
  type F32
  display Box Size Z
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 4 SphereRadius
  id dc97ee56-32e1-542e-8848-2c5a17864970
  type F32
  display Sphere Radius
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 5 Priority
  id 207e90bf-29a8-510f-a68b-5c02b63797b0
  type I32
  display Priority
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 6 BlendDistance
  id 041deab5-794e-558c-b9ad-3617cedbcef9
  type F32
  display Blend Distance
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 7 Weight
  id 100e3b3c-2843-52b6-8eda-b64e52e122a0
  type F32
  display Weight
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 8 Layers
  id 1032103a-167c-5ce8-a102-fe8cdb2cfad3
  type U32
  display Layers
  default None
  attributes [FieldAttribute { name: "ZoneLayers", arguments: Null }]
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 9 Profile
  id 5cf0a56a-487d-522e-81e3-a1b8a83e09e9
  type AssetRef { asset_type: Some(DescriptorRef { id: DescriptorId(40329a93), key: DescriptorKey("acacia.zone.zoneprofile") }) }
  display Profile
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
"#;

const DEFAULT_VALUE_PIN: &str = r#"table
  BlendDistance = float 0.0
  BoxSizeX = float 1.0
  BoxSizeY = float 1.0
  BoxSizeZ = float 1.0
  Layers = int 1
  Priority = int 0
  Profile = string "00000000-0000-0000-0000-000000000000"
  Shape = string "Global"
  SphereRadius = float 0.5
  Weight = float 1.0
"#;

fn assert_same(actual: &Zone3D, expected: &Zone3D) {
    assert_eq!(actual.shape, expected.shape);
    assert_eq!(actual.box_size, expected.box_size);
    assert_eq!(actual.sphere_radius, expected.sphere_radius);
    assert_eq!(actual.priority, expected.priority);
    assert_eq!(actual.blend_distance, expected.blend_distance);
    assert_eq!(actual.weight, expected.weight);
    assert_eq!(actual.layers, expected.layers);
    assert_eq!(actual.profile.id(), expected.profile.id());
}

#[test]
fn zone3d_descriptor_pins_its_ids_keys_and_defaults() {
    assert_eq!(
        descriptor_report(&Zone3D::component_descriptor()),
        DESCRIPTOR_PIN
    );
    assert_eq!(
        value_report(&Zone3D::default_component_value()),
        DEFAULT_VALUE_PIN
    );
}

#[test]
fn the_authored_default_decodes_to_the_rust_default() {
    let decoded = Zone3D::decode_component(&Zone3D::default_component_value()).unwrap();
    assert_same(&decoded, &Zone3D::default());

    let empty = Zone3D::decode_component(&Value::Table(Table::new())).unwrap();
    assert_same(&empty, &Zone3D::default());
}

#[test]
fn zone3d_round_trips_through_its_node_encoding() {
    let zone = Zone3D {
        shape: ZoneShape3D::Sphere,
        box_size: Vec3::new(1.5, 2.0, 3.25),
        sphere_radius: 4.5,
        priority: -3,
        blend_distance: 2.5,
        weight: 0.75,
        layers: 0b101,
        profile: Handle::new(AssetId::new()),
    };

    let decoded = Zone3D::decode_component(&zone.encode_component()).unwrap();
    assert_same(&decoded, &zone);
}

#[test]
fn an_unknown_shape_is_rejected() {
    let mut table = Table::new();
    table.insert("Shape".to_string(), Value::String("Cone".to_string()));

    let error = Zone3D::decode_component(&Value::Table(table)).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("field 'Shape' has invalid value 'Cone'"),
        "{error}"
    );
}

#[test]
fn install_registers_the_descriptor_and_the_override_registry() {
    let mut world = World::new();
    world.insert_resource(NodeComponentRegistry::new());
    install(&mut world);

    let registry = world.get_resource::<NodeComponentRegistry>().unwrap();
    assert!(registry.get_by_name(Zone3D::COMPONENT_NAME).is_some());
    drop(registry);
    assert!(world.get_resource::<ZoneOverrideRegistry>().is_some());
}
