//! `NodeComponentDescriptor` registrations for the sort marker components and
//! `ParallaxLayer`, plus the authored shape the parallax layer's scroll factor
//! needs that no single wire key carries.
//!
//! The two markers keep a hand-written registration: they are field-less unit
//! structs, so there is no field list for `#[derive(NodeComponent)]` to read,
//! and their decoder admits any value rather than requiring a table.

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_binary::Table;
use acacia_core::{ComponentTypeId, Vector2};
use acacia_node::node_component::{field_error, group_key};
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use crate::sort::{IsometricSort, ParallaxLayer, YSort};

#[cfg(feature = "authoring")]
fn two_axis_fields(field: &str, display: &str) -> Vec<desc::FieldDescriptor> {
    ["X", "Y"]
        .into_iter()
        .map(|axis| {
            desc::FieldDescriptor::new(format!("{field}{axis}"), desc::FieldType::F32)
                .with_display_name(format!("{display} {axis}"))
        })
        .collect()
}

#[cfg(not(feature = "authoring"))]
fn two_axis_fields(field: &str, _: &str) -> Vec<desc::FieldDescriptor> {
    ["X", "Y"]
        .into_iter()
        .map(|axis| desc::FieldDescriptor::new(format!("{field}{axis}"), desc::FieldType::F32))
        .collect()
}

fn encode_two_axes(value: &Vector2, field: &str, table: &mut Table) {
    for (axis, component) in ["X", "Y"].into_iter().zip(value.to_array()) {
        table.insert(format!("{field}{axis}"), component.encode_field());
    }
}

/// A parallax scroll factor authors as two scalars suffixed `X` and `Y`, each
/// defaulting to one — the factor that moves a layer with the world without
/// parallax when neither key is authored.
///
/// It stays separate from the directional light's two-axis adapter, whose
/// default is the down vector rather than a neutral one.
pub struct ParallaxScrollKeys;

impl DescriptorFieldGroup for ParallaxScrollKeys {
    type Value = Vector2;

    fn group_fields(field: &str, display: &str) -> Vec<desc::FieldDescriptor> {
        two_axis_fields(field, display)
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        encode_two_axes(value, field, table);
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        Ok(Vector2::new(
            group_key(component, &format!("{field}X"), table, 1.0)?,
            group_key(component, &format!("{field}Y"), table, 1.0)?,
        ))
    }
}

/// Repeat step per axis (`RepeatSizeX`, `RepeatSizeY`), defaulting to zero
/// (repeating off) and refusing negative values on load.
pub struct ParallaxRepeatSizeKeys;

impl DescriptorFieldGroup for ParallaxRepeatSizeKeys {
    type Value = Vector2;

    fn group_fields(field: &str, display: &str) -> Vec<desc::FieldDescriptor> {
        two_axis_fields(field, display)
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        encode_two_axes(value, field, table);
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let kx = format!("{field}X");
        let ky = format!("{field}Y");
        let x: f32 = group_key(component, &kx, table, 0.0)?;
        if x < 0.0 {
            return Err(field_error(component, &kx, "must be non-negative"));
        }
        let y: f32 = group_key(component, &ky, table, 0.0)?;
        if y < 0.0 {
            return Err(field_error(component, &ky, "must be non-negative"));
        }
        Ok(Vector2::new(x, y))
    }
}

/// Autoscroll velocity per axis (`AutoscrollX`, `AutoscrollY`), defaulting to
/// zero.
pub struct ParallaxAutoscrollKeys;

impl DescriptorFieldGroup for ParallaxAutoscrollKeys {
    type Value = Vector2;

    fn group_fields(field: &str, display: &str) -> Vec<desc::FieldDescriptor> {
        two_axis_fields(field, display)
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        encode_two_axes(value, field, table);
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        Ok(Vector2::new(
            group_key(component, &format!("{field}X"), table, 0.0)?,
            group_key(component, &format!("{field}Y"), table, 0.0)?,
        ))
    }
}

pub fn register_ysort_descriptor(registry: &mut NodeComponentRegistry) {
    register_marker(
        registry,
        "YSort",
        "acacia.render2d.YSort",
        desc::EditorIcons::BARS_ARROW_DOWN,
        |w, e| {
            w.add_component(e, YSort);
            Ok(())
        },
    );
}

pub fn register_isometric_sort_descriptor(registry: &mut NodeComponentRegistry) {
    register_marker(
        registry,
        "IsometricSort",
        "acacia.render2d.IsometricSort",
        desc::EditorIcons::SQUARES_2X2,
        |w, e| {
            w.add_component(e, IsometricSort);
            Ok(())
        },
    );
}

/// Register the node descriptor and codecs for `ParallaxLayer`.
///
/// `#[derive(NodeComponent)]` on the component builds the registration from its
/// field list; this only hands it to the registry.
pub fn register_parallax_layer_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(ParallaxLayer::node_component_registration());
}

fn register_marker(
    registry: &mut NodeComponentRegistry,
    schema_name: &'static str,
    descriptor_key: &'static str,
    icon: &'static str,
    add_component: fn(&mut acacia_ecs::World, acacia_core::Entity) -> Result<(), NodeError>,
) {
    if registry.get_by_name(schema_name).is_some() {
        return;
    }
    let type_id_owner: fn() -> ComponentTypeId = match schema_name {
        "YSort" => || ComponentTypeId::of::<YSort>(),
        "IsometricSort" => || ComponentTypeId::of::<IsometricSort>(),
        _ => panic!("register_marker: unsupported schema name {}", schema_name),
    };
    let type_id = type_id_owner();

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(move |world, entity| {
        let present = match schema_name {
            "YSort" => world.get_component::<YSort>(entity).map(|_| ()),
            "IsometricSort" => world.get_component::<IsometricSort>(entity).map(|_| ()),
            _ => None,
        };
        if present.is_none() {
            return Ok(None);
        }
        Ok(Some(acacia_binary::Value::Table(acacia_binary::Table::new())))
    });

    let deserialize_fn: acacia_node::DeserializeFn =
        Arc::new(move |world, entity, _value| add_component(world, entity));

    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        Ok(acacia_binary::Value::Table(acacia_binary::Table::new()))
    }));

    let cd = desc::component_descriptor!(
        desc::DescriptorKey::new(descriptor_key).unwrap(),
        schema_name,
        match schema_name {
            "YSort" => "Y Sort",
            "IsometricSort" => "Isometric Sort",
            _ => schema_name,
        },
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires2D,
    )
    .with_icon(icon);

    let descriptor =
        NodeComponentDescriptor::with_component_descriptor(schema_name, cd, type_id, deserialize_fn, Vec::new());
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(serialize_fn, default_fn);
    registry.register_custom(descriptor);
}

#[cfg(test)]
#[path = "tests/sort_serde/mod.rs"]
mod tests;
