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
use acacia_core::ComponentTypeId;
use acacia_node::node_component::group_key;
use acacia_node::{
    DescriptorField, DescriptorFieldGroup, NodeComponentDescriptor, NodeComponentRegistry,
    NodeError,
};
use glam::Vec2;

use crate::sort::{IsometricSort, ParallaxLayer, YSort};

/// A parallax scroll factor authors as two scalars suffixed `X` and `Y`, each
/// defaulting to one — the factor that moves a layer with the camera, so a
/// layer authored without either key simply does not parallax.
///
/// It stays separate from the directional light's two-axis adapter, whose
/// default is the down vector rather than a neutral one.
pub struct ParallaxScrollKeys;

impl DescriptorFieldGroup for ParallaxScrollKeys {
    type Value = Vec2;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        ["X", "Y"]
            .into_iter()
            .map(|axis| {
                desc::field_descriptor!(
                    format!("{field}{axis}"),
                    format!("{_display} {axis}"),
                    desc::FieldType::F32,
                )
            })
            .collect()
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        for (axis, component) in ["X", "Y"].into_iter().zip(value.to_array()) {
            table.insert(format!("{field}{axis}"), component.encode_field());
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        Ok(Vec2::new(
            group_key(component, &format!("{field}X"), table, 1.0)?,
            group_key(component, &format!("{field}Y"), table, 1.0)?,
        ))
    }
}

pub fn register_ysort_descriptor(registry: &mut NodeComponentRegistry) {
    register_marker(registry, "YSort", "acacia.render2d.YSort", |w, e| {
        w.add_component(e, YSort);
        Ok(())
    });
}

pub fn register_isometric_sort_descriptor(registry: &mut NodeComponentRegistry) {
    register_marker(
        registry,
        "IsometricSort",
        "acacia.render2d.IsometricSort",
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
        Ok(Some(acacia_binary::Value::Table(
            acacia_binary::Table::new(),
        )))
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
    );

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        cd,
        type_id,
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(serialize_fn, default_fn);
    registry.register_custom(descriptor);
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_binary::Value;
    use acacia_ecs::World;
    use acacia_node::node_component::equivalence::{descriptor_report, value_report};
    use acacia_node::NodeComponent;

    /// The `DescriptorId` and both `FieldId`s of `ParallaxLayer`, spelled out.
    ///
    /// These UUIDs are a cross-process contract: baked node files and the
    /// managed side address this component and its fields by them. They are the
    /// values the hand-written descriptor produced before the derive replaced
    /// it, so any change to the descriptor key, the field names or the field
    /// order that would silently re-seed them fails here instead.
    const PARALLAX_DESCRIPTOR_PIN: &str = "\
component ParallaxLayer
key acacia.render2d.ParallaxLayer
id 69967e89-7414-5160-923c-7a66d23ce5ff
display Parallax Layer
category Rendering
classification ComponentClassification { authoring: true, runtime_only: false, hidden: false, serializable: true, script_visible: true }
dimension Requires2D
required 0
layout_hash None
field 0 ScrollX
  id 3b92cf7a-305c-5001-968d-2b1d41e9e760
  type F32
  display Scroll X
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 1 ScrollY
  id 11aa0e7a-c91a-50a6-ac09-b2580b4ad6f0
  type F32
  display Scroll Y
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
";

    /// The authored table a freshly added `ParallaxLayer` starts from.
    const PARALLAX_DEFAULT_VALUE_PIN: &str = "\
table
  ScrollX = float 1.0
  ScrollY = float 1.0
";

    #[test]
    fn parallax_descriptor_ids_are_unchanged() {
        assert_eq!(
            descriptor_report(&ParallaxLayer::component_descriptor()),
            PARALLAX_DESCRIPTOR_PIN
        );
    }

    #[test]
    fn parallax_authored_default_is_unchanged() {
        assert_eq!(
            value_report(&ParallaxLayer::default_component_value()),
            PARALLAX_DEFAULT_VALUE_PIN
        );
    }

    /// A table carrying neither key decodes to the factor that moves a layer
    /// with the camera, not to the vector type's own zero.
    #[test]
    fn absent_scroll_keys_decode_to_their_own_defaults() {
        let mut world = World::new();
        world.register_component::<ParallaxLayer>("ParallaxLayer");
        let mut registry = NodeComponentRegistry::new();
        register_parallax_layer_descriptor(&mut registry);

        let entity = world.spawn();
        let descriptor = registry.get_by_name("ParallaxLayer").unwrap();
        (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(Table::new())).unwrap();

        let layer = world.get_component::<ParallaxLayer>(entity).unwrap();
        assert_eq!(layer.scroll_factor, Vec2::ONE);
    }

    #[test]
    fn ysort_descriptor_round_trips_marker() {
        let mut world = World::new();
        world.register_component::<YSort>("YSort");
        let mut registry = NodeComponentRegistry::new();
        register_ysort_descriptor(&mut registry);

        let e = world.spawn();
        world.add_component(e, YSort);

        let d = registry.get_by_name("YSort").unwrap();
        let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
            .unwrap()
            .unwrap();
        let loaded = world.spawn();
        (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

        assert!(world.get_component::<YSort>(loaded).is_some());
    }

    #[test]
    fn parallax_descriptor_round_trips() {
        let mut world = World::new();
        world.register_component::<ParallaxLayer>("ParallaxLayer");
        let mut registry = NodeComponentRegistry::new();
        register_parallax_layer_descriptor(&mut registry);

        let e = world.spawn();
        world.add_component(
            e,
            ParallaxLayer {
                scroll_factor: Vec2::new(0.5, 0.7),
            },
        );

        let d = registry.get_by_name("ParallaxLayer").unwrap();
        let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
            .unwrap()
            .unwrap();
        let loaded = world.spawn();
        (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

        let p = world.get_component::<ParallaxLayer>(loaded).unwrap();
        assert_eq!(p.scroll_factor, Vec2::new(0.5, 0.7));
    }
}
