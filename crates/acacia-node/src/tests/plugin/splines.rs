use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use acacia_binary::{Table, Value};
use acacia_curve::SplineTangentMode;
#[cfg(feature = "dimension-2d")]
use acacia_curve::{Spline2D, SplinePoint2D};
#[cfg(feature = "dimension-3d")]
use acacia_curve::{Spline3D, SplinePoint3D};
use acacia_ecs::World;

use crate::registry::{NodeComponentDescriptor, NodeComponentRegistry};

fn round_trip<T: acacia_ecs::Component + Clone + PartialEq + core::fmt::Debug>(
    descriptor: &NodeComponentDescriptor,
    component: T,
) -> Value {
    let mut source = World::new();
    super::super::register_node_runtime_components(&mut source);
    let entity = source.spawn();
    source.add_component(entity, component.clone());
    let value = descriptor.serialize_fn.as_ref().unwrap()(&source, entity)
        .unwrap()
        .unwrap();
    let mut target = World::new();
    super::super::register_node_runtime_components(&mut target);
    let loaded = target.spawn();
    (descriptor.deserialize_fn)(&mut target, loaded, &value).unwrap();
    assert_eq!(target.get_component::<T>(loaded).as_deref(), Some(&component));
    value
}

fn decode_error(descriptor: &NodeComponentDescriptor, value: Value) -> String {
    let mut world = World::new();
    super::super::register_node_runtime_components(&mut world);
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
    super::super::splines::register_spline2d_node_descriptor(&mut registry);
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
            position: glam::Vec2::new(index as f32, 1.5),
            in_tangent: glam::Vec2::new(-0.5, index as f32),
            out_tangent: glam::Vec2::new(0.25, -1.0),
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
    let mut world = World::new();
    super::super::register_node_runtime_components(&mut world);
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
    assert_eq!(loaded.points()[0].in_tangent, glam::Vec2::ZERO);
}

#[cfg(feature = "dimension-2d")]
#[test]
fn a_2d_point_table_codec_is_the_one_the_spline_saves_with() {
    use crate::plugin::splines::{decode_spline_point2d, encode_spline_point2d, spline_point2d_fields};

    let fields = spline_point2d_fields();
    let names: Vec<_> = fields.iter().map(|field| field.name.as_str()).collect();
    assert_eq!(names, ["Position", "InTangent", "OutTangent", "Mode"]);
    let mut registry = NodeComponentRegistry::new();
    super::super::splines::register_spline2d_node_descriptor(&mut registry);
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
        position: glam::Vec2::new(1.0, -2.0),
        in_tangent: glam::Vec2::new(-0.5, 0.0),
        out_tangent: glam::Vec2::new(0.5, 0.25),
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
    super::super::splines::register_spline2d_node_descriptor(&mut registry);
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
    super::super::splines::register_spline3d_node_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Spline3D").unwrap();
    assert_eq!(descriptor.component_descriptor.key.as_str(), "acacia.curve.Spline3D");
    let points = vec![
        SplinePoint3D {
            position: glam::Vec3::new(1.0, 2.0, 3.0),
            in_tangent: glam::Vec3::new(-1.0, 0.0, 0.5),
            out_tangent: glam::Vec3::new(1.0, 0.0, -0.5),
            mode: SplineTangentMode::Broken,
            roll: 0.75,
        },
        SplinePoint3D {
            position: glam::Vec3::new(4.0, 0.0, -2.0),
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
fn the_node_runtime_registers_both_splines() {
    let mut world = World::new();
    super::super::ensure_node_runtime(&mut world);
    {
        let registry = world.get_resource::<NodeComponentRegistry>().unwrap();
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
