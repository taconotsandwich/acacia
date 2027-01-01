use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use acacia_binary::{Table, Value};
use acacia_ecs::World;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry};

use crate::SplineTangentMode;
use crate::engine::install_splines;
#[cfg(feature = "dimension-2d")]
use crate::engine::register_spline2d_node_descriptor;
#[cfg(feature = "dimension-3d")]
use crate::engine::register_spline3d_node_descriptor;
#[cfg(feature = "dimension-2d")]
use crate::{Spline2D, SplinePoint2D};
#[cfg(feature = "dimension-3d")]
use crate::{Spline3D, SplinePoint3D};

/// A world with the node runtime's components and the splines installed.
fn spline_world() -> World {
    let mut world = World::new();
    acacia_node::register_node_runtime_components(&mut world);
    install_splines(&mut world);
    world
}

fn round_trip<T: acacia_ecs::Component + Clone + PartialEq + core::fmt::Debug>(
    descriptor: &NodeComponentDescriptor,
    component: T,
) -> Value {
    let mut source = spline_world();
    let entity = source.spawn();
    source.add_component(entity, component.clone());
    let value = descriptor.serialize_fn.as_ref().unwrap()(&source, entity)
        .unwrap()
        .unwrap();
    let mut target = spline_world();
    let loaded = target.spawn();
    (descriptor.deserialize_fn)(&mut target, loaded, &value).unwrap();
    assert_eq!(target.get_component::<T>(loaded).as_deref(), Some(&component));
    value
}

fn decode_error(descriptor: &NodeComponentDescriptor, value: Value) -> String {
    let mut world = spline_world();
    let entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity, &value)
        .unwrap_err()
        .to_string()
}

fn vector(values: &[f64]) -> Value {
    Value::Array(values.iter().map(|value| Value::Float(*value)).collect())
}

fn spline_table(points: Vec<Value>, closed: bool) -> Value {
    let mut table = Table::new();
    table.insert("Points".to_string(), Value::Array(points));
    table.insert("Closed".to_string(), Value::Boolean(closed));
    Value::Table(table)
}

fn point_table(entries: &[(&str, Value)]) -> Value {
    Value::Table(
        entries
            .iter()
            .map(|(key, value)| (key.to_string(), value.clone()))
            .collect(),
    )
}

#[cfg(feature = "dimension-2d")]
#[test]
fn a_2d_spline_saves_its_points_and_closure_and_loads_them_back() {
    let mut registry = NodeComponentRegistry::new();
    register_spline2d_node_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Spline2D").unwrap();
    assert_eq!(descriptor.component_descriptor.key.as_str(), "acacia.curve.Spline2D");
    let modes = [
        SplineTangentMode::Linear,
        SplineTangentMode::Auto,
        SplineTangentMode::Continuous,
        SplineTangentMode::Broken,
    ];
    let points = modes
        .iter()
        .enumerate()
        .map(|(index, mode)| SplinePoint2D {
            position: acacia_core::Vector2::new(index as f32, 1.5),
            in_tangent: acacia_core::Vector2::new(-0.5, index as f32),
            out_tangent: acacia_core::Vector2::new(0.25, -1.0),
            mode: *mode,
        })
        .collect();
    let spline = Spline2D::default().with_points(points).unwrap().with_closed(true);
    let value = round_trip(descriptor, spline);
    let table = value.as_table().unwrap();
    assert_eq!(table.get("Closed"), Some(&Value::Boolean(true)));
    let saved = table.get("Points").and_then(Value::as_array).unwrap();
    let names: Vec<_> = saved
        .iter()
        .map(|point| point.as_table().unwrap().get("Mode").cloned().unwrap())
        .collect();
    assert_eq!(
        names,
        ["Linear", "Auto", "Continuous", "Broken"].map(|name| Value::String(name.into()))
    );
    assert_eq!(
        saved[1].as_table().unwrap().get("InTangent"),
        Some(&vector(&[-0.5, 1.0]))
    );

    let default = (descriptor.default_fn.as_ref().unwrap())().unwrap();
    assert_eq!(default, spline_table(vec![], false));
    let mut world = spline_world();
    let entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(Table::new())).unwrap();
    assert_eq!(
        world.get_component::<Spline2D>(entity).as_deref(),
        Some(&Spline2D::default())
    );
    let sparse = spline_table(vec![point_table(&[("Position", vector(&[2.0, 3.0]))])], false);
    (descriptor.deserialize_fn)(&mut world, entity, &sparse).unwrap();
    let loaded = world.get_component::<Spline2D>(entity).unwrap();
    assert_eq!(loaded.points()[0].mode, SplineTangentMode::Linear);
    assert_eq!(loaded.points()[0].in_tangent, acacia_core::Vector2::ZERO);
}

#[cfg(feature = "dimension-2d")]
#[test]
fn a_2d_point_table_codec_is_the_one_the_spline_saves_with() {
    use crate::engine::{decode_spline_point2d, encode_spline_point2d, spline_point2d_fields};

    let fields = spline_point2d_fields();
    let names: Vec<_> = fields.iter().map(|field| field.name.as_str()).collect();
    assert_eq!(names, ["Position", "InTangent", "OutTangent", "Mode"]);
    let mut registry = NodeComponentRegistry::new();
    register_spline2d_node_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Spline2D").unwrap();
    let points = descriptor
        .component_descriptor
        .fields
        .iter()
        .find(|field| field.name == "Points")
        .unwrap();
    assert_eq!(
        points.ty,
        acacia_api_desc::FieldType::Array {
            element: alloc::boxed::Box::new(acacia_api_desc::FieldType::Table { fields }),
        }
    );

    let point = SplinePoint2D {
        position: acacia_core::Vector2::new(1.0, -2.0),
        in_tangent: acacia_core::Vector2::new(-0.5, 0.0),
        out_tangent: acacia_core::Vector2::new(0.5, 0.25),
        mode: SplineTangentMode::Auto,
    };
    let table = encode_spline_point2d(&point);
    assert_eq!(table.get("Position"), Some(&vector(&[1.0, -2.0])));
    assert_eq!(table.get("Mode"), Some(&Value::String("Auto".into())));
    assert_eq!(decode_spline_point2d("Terrain2D", &table).unwrap(), point);
    let mut sharp = table.clone();
    sharp.insert("Mode".to_string(), Value::String("Sharp".into()));
    let error = decode_spline_point2d("Terrain2D", &sharp).unwrap_err().to_string();
    assert!(error.contains("Terrain2D"), "{error}");
    assert!(
        error.contains("field 'Mode' must name a spline tangent mode"),
        "{error}"
    );
}

#[cfg(feature = "dimension-2d")]
#[test]
fn a_2d_spline_refuses_malformed_tables() {
    let mut registry = NodeComponentRegistry::new();
    register_spline2d_node_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Spline2D").unwrap();
    let cases = [
        (Value::Boolean(true), "expected value table"),
        (
            point_table(&[("Points", Value::Boolean(false))]),
            "field 'Points' must be an array",
        ),
        (
            spline_table(vec![Value::Integer(1)], false),
            "field 'Points' must contain point tables",
        ),
        (
            spline_table(vec![point_table(&[("Mode", Value::String("Smooth".into()))])], false),
            "field 'Mode' must name a spline tangent mode",
        ),
        (
            spline_table(vec![point_table(&[("Position", vector(&[1.0]))])], false),
            "field 'Position' must be a 2-element array",
        ),
        (
            spline_table(vec![point_table(&[("Position", Value::Float(1.0))])], false),
            "field 'Position' must be a 2-element array",
        ),
        (
            spline_table(
                vec![point_table(&[("OutTangent", vector(&[f64::INFINITY, 0.0]))])],
                false,
            ),
            "field 'Points' spline point positions, tangents and rolls must be finite",
        ),
        (
            point_table(&[("Closed", Value::Integer(1))]),
            "field 'Closed' must be a boolean",
        ),
    ];
    for (value, message) in cases {
        let error = decode_error(descriptor, value);
        assert!(error.contains(message), "{error} does not mention {message}");
    }
}

#[cfg(feature = "dimension-3d")]
#[test]
fn a_3d_spline_saves_its_rolls_and_loads_them_back() {
    let mut registry = NodeComponentRegistry::new();
    register_spline3d_node_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Spline3D").unwrap();
    assert_eq!(descriptor.component_descriptor.key.as_str(), "acacia.curve.Spline3D");
    let points = vec![
        SplinePoint3D {
            position: acacia_core::Vector3::new(1.0, 2.0, 3.0),
            in_tangent: acacia_core::Vector3::new(-1.0, 0.0, 0.5),
            out_tangent: acacia_core::Vector3::new(1.0, 0.0, -0.5),
            mode: SplineTangentMode::Broken,
            roll: 0.75,
        },
        SplinePoint3D {
            position: acacia_core::Vector3::new(4.0, 0.0, -2.0),
            mode: SplineTangentMode::Auto,
            ..SplinePoint3D::default()
        },
    ];
    let spline = Spline3D::default().with_points(points).unwrap();
    let value = round_trip(descriptor, spline);
    let first = value
        .as_table()
        .unwrap()
        .get("Points")
        .and_then(Value::as_array)
        .unwrap()[0]
        .as_table()
        .unwrap()
        .clone();
    assert_eq!(first.get("Position"), Some(&vector(&[1.0, 2.0, 3.0])));
    assert_eq!(first.get("Roll"), Some(&Value::Float(0.75)));
    assert_eq!(
        (descriptor.default_fn.as_ref().unwrap())().unwrap(),
        spline_table(vec![], false)
    );
    let error = decode_error(
        descriptor,
        spline_table(vec![point_table(&[("Roll", Value::Float(f64::NAN))])], false),
    );
    assert!(error.contains("must be finite"), "{error}");
    let error = decode_error(
        descriptor,
        spline_table(vec![point_table(&[("InTangent", vector(&[1.0, 2.0]))])], false),
    );
    assert!(error.contains("field 'InTangent' must be a 3-element array"), "{error}");
}

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn installing_splines_registers_both_components_and_descriptors() {
    let mut world = World::new();
    acacia_node::ensure_node_runtime(&mut world);
    install_splines(&mut world);
    install_splines(&mut world);
    {
        let registry = world.get_resource::<NodeComponentRegistry>().unwrap();
        let names: Vec<&str> = registry.descriptors().map(|descriptor| descriptor.name).collect();
        assert_eq!(names[names.len() - 3..], ["NodeRole", "Spline2D", "Spline3D"]);
        for (name, dimension) in [
            ("Spline2D", acacia_api_desc::ComponentDimension::Requires2D),
            ("Spline3D", acacia_api_desc::ComponentDimension::Requires3D),
        ] {
            let descriptor = registry.get_by_name(name).unwrap();
            assert_eq!(descriptor.component_descriptor.dimension, dimension, "{name}");
            assert!(descriptor.serialize_fn.is_some(), "{name}");
        }
    }
    let entity = world.spawn();
    world.add_component(entity, Spline2D::default());
    world.add_component(entity, Spline3D::default());
    assert!(world.get_component::<Spline2D>(entity).is_some());
}

/// The `Spline2D` of `saved_splines` as a node file holds it: the component and
/// its fields keyed by the descriptor ids `acacia.curve.Spline2D` seeds.
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
const SAVED_SPLINE2D: &str = r#"[node.components.71e5347f-8c1c-581a-8da6-e9729c851970.fields]
682591fc-512d-5dc6-a2f2-53c2fe0ea4a4 = true

[[node.components.71e5347f-8c1c-581a-8da6-e9729c851970.fields.3e74677f-e677-5e25-8b85-849a6a439808]]
InTangent = [
    -0.5,
    0.25,
]
Mode = "Broken"
OutTangent = [
    0.5,
    -0.25,
]
Position = [
    0.0,
    1.5,
]

[[node.components.71e5347f-8c1c-581a-8da6-e9729c851970.fields.3e74677f-e677-5e25-8b85-849a6a439808]]
InTangent = [
    0.0,
    0.0,
]
Mode = "Auto"
OutTangent = [
    0.0,
    0.0,
]
Position = [
    4.0,
    -2.0,
]
"#;

/// The `Spline3D` of `saved_splines` as a node file holds it, keyed by the
/// descriptor ids `acacia.curve.Spline3D` seeds.
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
const SAVED_SPLINE3D: &str = r#"[node.components.0de8f70b-bb1a-5612-91fa-49aeeb33d6ce.fields]
7e27a70a-93e3-59fc-94ce-0bf59f9293bd = false

[[node.components.0de8f70b-bb1a-5612-91fa-49aeeb33d6ce.fields.1f8a3de1-28c4-5299-8ed4-7db1d39a7498]]
InTangent = [
    -1.0,
    0.0,
    0.5,
]
Mode = "Continuous"
OutTangent = [
    1.0,
    0.0,
    -0.5,
]
Position = [
    1.0,
    2.0,
    3.0,
]
Roll = 0.75

[[node.components.0de8f70b-bb1a-5612-91fa-49aeeb33d6ce.fields.1f8a3de1-28c4-5299-8ed4-7db1d39a7498]]
InTangent = [
    0.0,
    0.0,
    0.0,
]
Mode = "Linear"
OutTangent = [
    0.0,
    0.0,
    0.0,
]
Position = [
    0.0,
    0.0,
    0.0,
]
Roll = 0.0
"#;

/// A world with the node runtime and the splines, holding a 2D node with a closed
/// `Spline2D` and a 3D node with an open `Spline3D`.
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
fn saved_splines() -> (World, [acacia_core::Entity; 2]) {
    use acacia_node::{NodeDimension, create_node};

    let mut world = World::new();
    acacia_node::ensure_node_runtime(&mut world);
    install_splines(&mut world);
    let flat = create_node(&mut world, NodeDimension::D2);
    world.assign_specific_id(flat, uuid::Uuid::from_u128(2));
    let points = vec![
        SplinePoint2D {
            position: acacia_core::Vector2::new(0.0, 1.5),
            in_tangent: acacia_core::Vector2::new(-0.5, 0.25),
            out_tangent: acacia_core::Vector2::new(0.5, -0.25),
            mode: SplineTangentMode::Broken,
        },
        SplinePoint2D {
            position: acacia_core::Vector2::new(4.0, -2.0),
            mode: SplineTangentMode::Auto,
            ..SplinePoint2D::default()
        },
    ];
    world.add_component(flat, Spline2D::default().with_points(points).unwrap().with_closed(true));
    let deep = create_node(&mut world, NodeDimension::D3);
    world.assign_specific_id(deep, uuid::Uuid::from_u128(3));
    let points = vec![
        SplinePoint3D {
            position: acacia_core::Vector3::new(1.0, 2.0, 3.0),
            in_tangent: acacia_core::Vector3::new(-1.0, 0.0, 0.5),
            out_tangent: acacia_core::Vector3::new(1.0, 0.0, -0.5),
            mode: SplineTangentMode::Continuous,
            roll: 0.75,
        },
        SplinePoint3D::default(),
    ];
    world.add_component(deep, Spline3D::default().with_points(points).unwrap());
    (world, [flat, deep])
}

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn a_node_file_saves_both_splines_under_their_descriptor_ids_and_loads_them_back() {
    use acacia_node::{canonicalize_node_components, load_node_into_world, save_world_node, to_toml_string};

    let (source, nodes) = saved_splines();
    let file = save_world_node(&source, uuid::Uuid::from_u128(1), "Splines", &nodes).unwrap();
    let text = to_toml_string(&file).unwrap();
    assert!(text.contains(SAVED_SPLINE2D), "{text}");
    assert!(text.contains(SAVED_SPLINE3D), "{text}");

    let registry = source.resource::<NodeComponentRegistry>();
    let (canonical, issues) = canonicalize_node_components(&file, &registry);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(to_toml_string(&canonical).unwrap(), text);

    let mut loaded = World::new();
    acacia_node::ensure_node_runtime(&mut loaded);
    install_splines(&mut loaded);
    load_node_into_world(&mut loaded, &text).unwrap();
    let [flat, deep] = nodes.map(|node| loaded.lookup_by_id(source.get_entity_id(node).unwrap()).unwrap());
    assert_eq!(
        loaded.get_component::<Spline2D>(flat).as_deref(),
        source.get_component::<Spline2D>(nodes[0]).as_deref()
    );
    assert_eq!(
        loaded.get_component::<Spline3D>(deep).as_deref(),
        source.get_component::<Spline3D>(nodes[1]).as_deref()
    );
}
