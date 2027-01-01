//! The spline components on nodes: their world registration and node descriptors.
//!
//! A spline saves as a `Closed` flag and a `Points` array of point tables. The 2D
//! point table's fields and codec are public, so a component that saves its own
//! points as a `Spline2D` does, with keys of its own beside them, reads and writes
//! the same keys.

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_core::ComponentTypeId;
use acacia_ecs::World;
#[cfg(any(feature = "authoring", test))]
use acacia_node::SerializeFn;
use acacia_node::node_component::{expect_table, field_error, group_key};
use acacia_node::{DescriptorField, DeserializeFn, NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use crate::SplineTangentMode;
#[cfg(feature = "dimension-2d")]
use crate::{Spline2D, SplinePoint2D};
#[cfg(feature = "dimension-3d")]
use crate::{Spline3D, SplinePoint3D};

const POINTS: &str = "Points";
const CLOSED: &str = "Closed";
const MODES: [(&str, SplineTangentMode); 4] = [
    ("Linear", SplineTangentMode::Linear),
    ("Auto", SplineTangentMode::Auto),
    ("Continuous", SplineTangentMode::Continuous),
    ("Broken", SplineTangentMode::Broken),
];

/// Install splines into `world`: the `Spline2D` and `Spline3D` components of the
/// dimensions this build has and, when the world holds a node registry, their node
/// descriptors.
pub fn install_splines(world: &mut World) {
    #[cfg(feature = "dimension-3d")]
    world.register_component::<Spline3D>("Spline3D");
    #[cfg(feature = "dimension-2d")]
    world.register_component::<Spline2D>("Spline2D");
    if let Some(mut registry) = world.get_resource_mut::<NodeComponentRegistry>() {
        #[cfg(feature = "dimension-2d")]
        register_spline2d_node_descriptor(&mut registry);
        #[cfg(feature = "dimension-3d")]
        register_spline3d_node_descriptor(&mut registry);
    }
}

/// Register the `Spline2D` node descriptor, saved under `acacia.curve.Spline2D`, unless
/// `registry` holds it.
#[cfg(feature = "dimension-2d")]
pub fn register_spline2d_node_descriptor(registry: &mut NodeComponentRegistry) {
    const NAME: &str = "Spline2D";
    if registry.get_by_name(NAME).is_some() {
        return;
    }
    let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
        let (points, closed) = decode_spline(NAME, value, decode_spline_point2d)?;
        let spline = Spline2D::default()
            .with_points(points)
            .map_err(|error| field_error(NAME, POINTS, error.to_string()))?
            .with_closed(closed);
        world.add_component(entity, spline);
        Ok(())
    });
    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        NAME,
        spline_descriptor(
            "acacia.curve.Spline2D",
            NAME,
            desc::ComponentDimension::Requires2D,
            spline_point2d_fields(),
        ),
        ComponentTypeId::of::<Spline2D>(),
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = {
        let serialize_fn: SerializeFn = Arc::new(|world, entity| {
            Ok(world
                .get_component::<Spline2D>(entity)
                .map(|spline| encode_spline(spline.points().iter().map(encode_spline_point2d), spline.closed())))
        });
        descriptor.with_authoring(
            serialize_fn,
            Some(Arc::new(|| Ok(encode_spline([].into_iter(), false)))),
        )
    };
    registry.register_custom(descriptor);
}

/// Register the `Spline3D` node descriptor, saved under `acacia.curve.Spline3D`, unless
/// `registry` holds it.
#[cfg(feature = "dimension-3d")]
pub fn register_spline3d_node_descriptor(registry: &mut NodeComponentRegistry) {
    const NAME: &str = "Spline3D";
    if registry.get_by_name(NAME).is_some() {
        return;
    }
    let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
        let (points, closed) = decode_spline(NAME, value, decode_point3d)?;
        let spline = Spline3D::default()
            .with_points(points)
            .map_err(|error| field_error(NAME, POINTS, error.to_string()))?
            .with_closed(closed);
        world.add_component(entity, spline);
        Ok(())
    });
    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        NAME,
        spline_descriptor(
            "acacia.curve.Spline3D",
            NAME,
            desc::ComponentDimension::Requires3D,
            point_fields(&[
                ("Position", desc::FieldType::Vec3),
                ("InTangent", desc::FieldType::Vec3),
                ("OutTangent", desc::FieldType::Vec3),
                ("Roll", desc::FieldType::F32),
            ]),
        ),
        ComponentTypeId::of::<Spline3D>(),
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = {
        let serialize_fn: SerializeFn = Arc::new(|world, entity| {
            Ok(world
                .get_component::<Spline3D>(entity)
                .map(|spline| encode_spline(spline.points().iter().map(encode_point3d), spline.closed())))
        });
        descriptor.with_authoring(
            serialize_fn,
            Some(Arc::new(|| Ok(encode_spline([].into_iter(), false)))),
        )
    };
    registry.register_custom(descriptor);
}

/// The fields of one point table a `Spline2D` saves: `Position`, `InTangent` and
/// `OutTangent` as 2-element arrays and `Mode` by name.
#[cfg(feature = "dimension-2d")]
pub fn spline_point2d_fields() -> Vec<desc::FieldDescriptor> {
    point_fields(&[
        ("Position", desc::FieldType::Vec2),
        ("InTangent", desc::FieldType::Vec2),
        ("OutTangent", desc::FieldType::Vec2),
    ])
}

/// The fields of a point table carrying `vectors` and a tangent mode.
fn point_fields(vectors: &[(&'static str, desc::FieldType)]) -> Vec<desc::FieldDescriptor> {
    let mut fields: Vec<desc::FieldDescriptor> = vectors
        .iter()
        .map(|(field, ty)| desc::field_descriptor!(*field, *field, ty.clone()))
        .collect();
    fields.push(desc::field_descriptor!(
        "Mode",
        "Mode",
        desc::enum_field_type!(MODES.iter().map(|(name, _)| String::from(*name)).collect()),
    ));
    fields
}

/// The descriptor of a spline component whose point tables carry `fields`.
fn spline_descriptor(
    key: &'static str,
    name: &'static str,
    dimension: desc::ComponentDimension,
    fields: Vec<desc::FieldDescriptor>,
) -> desc::ComponentDescriptor {
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new(key).expect("spline descriptor key is valid"),
        name,
        name,
        desc::ComponentCategory::Core,
        desc::ComponentClassification::authoring(),
        dimension,
    )
    .with_icon(desc::EditorIcons::SHARE);
    descriptor.fields.push(desc::field_descriptor!(
        POINTS,
        POINTS,
        desc::FieldType::Array {
            element: Box::new(desc::FieldType::Table { fields }),
        },
    ));
    descriptor
        .fields
        .push(desc::field_descriptor!(CLOSED, CLOSED, desc::FieldType::Bool));
    descriptor
}

fn decode_spline<P>(
    component: &str,
    value: &Value,
    decode_point: fn(&str, &Table) -> Result<P, NodeError>,
) -> Result<(Vec<P>, bool), NodeError> {
    let table = expect_table(value, component)?;
    let closed = group_key(component, CLOSED, table, false)?;
    let Some(points) = table.get(POINTS) else {
        return Ok((Vec::new(), closed));
    };
    let points = points
        .as_array()
        .ok_or_else(|| field_error(component, POINTS, "must be an array"))?
        .iter()
        .map(|point| {
            let point = point
                .as_table()
                .ok_or_else(|| field_error(component, POINTS, "must contain point tables"))?;
            decode_point(component, point)
        })
        .collect::<Result<_, _>>()?;
    Ok((points, closed))
}

#[cfg(any(feature = "authoring", test))]
fn encode_spline(points: impl Iterator<Item = Table>, closed: bool) -> Value {
    let mut table = Table::new();
    table.insert(POINTS.to_string(), Value::Array(points.map(Value::Table).collect()));
    table.insert(CLOSED.to_string(), closed.encode_field());
    Value::Table(table)
}

fn decode_mode(component: &str, table: &Table) -> Result<SplineTangentMode, NodeError> {
    let name: String = group_key(component, "Mode", table, String::from("Linear"))?;
    MODES
        .iter()
        .find(|(candidate, _)| *candidate == name)
        .map(|(_, mode)| *mode)
        .ok_or_else(|| field_error(component, "Mode", "must name a spline tangent mode"))
}

#[cfg(any(feature = "dimension-2d", feature = "authoring", test))]
fn encode_mode(mode: SplineTangentMode) -> Value {
    let name = MODES
        .iter()
        .find(|(_, candidate)| *candidate == mode)
        .map_or("Linear", |(name, _)| *name);
    Value::String(name.to_string())
}

/// Reads an `N`-element float array, the shape a vector field saves as.
fn decode_vector<const N: usize>(component: &str, key: &str, table: &Table) -> Result<[f32; N], NodeError> {
    let Some(value) = table.get(key) else {
        return Ok([0.0; N]);
    };
    let items = value
        .as_array()
        .filter(|items| items.len() == N)
        .ok_or_else(|| field_error(component, key, alloc::format!("must be a {N}-element array")))?;
    let mut vector = [0.0; N];
    for (slot, item) in vector.iter_mut().zip(items) {
        *slot = f32::decode_field(component, key, item)?;
    }
    Ok(vector)
}

#[cfg(any(feature = "dimension-2d", feature = "authoring", test))]
fn encode_vector(vector: &[f32]) -> Value {
    Value::Array(vector.iter().map(DescriptorField::encode_field).collect())
}

/// Reads one point table a `Spline2D` saves; a missing key takes its zero value and
/// `Linear`, and `component` names the component in an error.
#[cfg(feature = "dimension-2d")]
pub fn decode_spline_point2d(component: &str, table: &Table) -> Result<SplinePoint2D, NodeError> {
    let vector = |key| decode_vector::<2>(component, key, table).map(acacia_core::Vector2::from_array);
    Ok(SplinePoint2D {
        position: vector("Position")?,
        in_tangent: vector("InTangent")?,
        out_tangent: vector("OutTangent")?,
        mode: decode_mode(component, table)?,
    })
}

/// Writes one point table as a `Spline2D` saves it.
#[cfg(feature = "dimension-2d")]
pub fn encode_spline_point2d(point: &SplinePoint2D) -> Table {
    let mut table = Table::new();
    table.insert("Position".to_string(), encode_vector(&point.position.to_array()));
    table.insert("InTangent".to_string(), encode_vector(&point.in_tangent.to_array()));
    table.insert("OutTangent".to_string(), encode_vector(&point.out_tangent.to_array()));
    table.insert("Mode".to_string(), encode_mode(point.mode));
    table
}

#[cfg(feature = "dimension-3d")]
fn decode_point3d(component: &str, table: &Table) -> Result<SplinePoint3D, NodeError> {
    let vector = |key| decode_vector::<3>(component, key, table).map(acacia_core::Vector3::from_array);
    Ok(SplinePoint3D {
        position: vector("Position")?,
        in_tangent: vector("InTangent")?,
        out_tangent: vector("OutTangent")?,
        mode: decode_mode(component, table)?,
        roll: group_key(component, "Roll", table, 0.0)?,
    })
}

#[cfg(all(feature = "dimension-3d", any(feature = "authoring", test)))]
fn encode_point3d(point: &SplinePoint3D) -> Table {
    let mut table = Table::new();
    table.insert("Position".to_string(), encode_vector(&point.position.to_array()));
    table.insert("InTangent".to_string(), encode_vector(&point.in_tangent.to_array()));
    table.insert("OutTangent".to_string(), encode_vector(&point.out_tangent.to_array()));
    table.insert("Mode".to_string(), encode_mode(point.mode));
    table.insert("Roll".to_string(), point.roll.encode_field());
    table
}
