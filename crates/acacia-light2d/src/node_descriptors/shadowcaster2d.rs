//! `NodeComponentDescriptor` registration for `ShadowCaster2D`.
//!
//! `shape` is a `Vec<Vec2>` serialized as a TOML array of `[x, y]` sub-arrays.
//! The field type uses `FieldType::Array { element: Box::new(FieldType::Vec2) }`
//! so the editor knows the element shape.

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::ComponentTypeId;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};
use glam::Vec2;

use super::serde_helpers::field_error;
use crate::components::ShadowCaster2D;

const SCHEMA_NAME: &str = "ShadowCaster2D";
const DESCRIPTOR_KEY: &str = "acacia.render2d.ShadowCaster2D";

#[cfg(any(feature = "authoring", test))]
fn vec2_to_toml(v: Vec2) -> acacia_binary::Value {
    acacia_binary::Value::Array(vec![
        acacia_binary::Value::Float(v.x as f64),
        acacia_binary::Value::Float(v.y as f64),
    ])
}

fn toml_to_vec2(value: &acacia_binary::Value, index: usize) -> Result<Vec2, NodeError> {
    let arr = value
        .as_array()
        .ok_or_else(|| NodeError::ComponentDeserialize {
            component: SCHEMA_NAME.to_string(),
            message: format!("shape[{index}] must be an array of [x, y]"),
        })?;
    if arr.len() != 2 {
        return Err(NodeError::ComponentDeserialize {
            component: SCHEMA_NAME.to_string(),
            message: format!("shape[{index}] must have exactly 2 elements"),
        });
    }
    let x = arr[0]
        .as_float()
        .or_else(|| arr[0].as_integer().map(|i| i as f64))
        .ok_or_else(|| field_error(SCHEMA_NAME, "shape[x]", "must be a float"))? as f32;
    let y = arr[1]
        .as_float()
        .or_else(|| arr[1].as_integer().map(|i| i as f64))
        .ok_or_else(|| field_error(SCHEMA_NAME, "shape[y]", "must be a float"))? as f32;
    Ok(Vec2::new(x, y))
}

pub fn register_shadowcaster2d_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(SCHEMA_NAME).is_some() {
        return;
    }

    let type_id = ComponentTypeId::of::<ShadowCaster2D>();

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(c) = world.get_component::<ShadowCaster2D>(entity) else {
            return Ok(None);
        };
        let shape_array = c.shape.iter().copied().map(vec2_to_toml).collect();
        let mut t = acacia_binary::Table::new();
        t.insert("Shape".into(), acacia_binary::Value::Array(shape_array));
        Ok(Some(acacia_binary::Value::Table(t)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let t = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: SCHEMA_NAME.to_string(),
                message: "expected value table".to_string(),
            })?;
        let shape = match t.get("Shape") {
            None => Vec::new(),
            Some(arr_val) => {
                let arr = arr_val
                    .as_array()
                    .ok_or_else(|| NodeError::ComponentDeserialize {
                        component: SCHEMA_NAME.to_string(),
                        message: "field 'Shape' must be an array".to_string(),
                    })?;
                arr.iter()
                    .enumerate()
                    .map(|(i, v)| toml_to_vec2(v, i))
                    .collect::<Result<Vec<Vec2>, NodeError>>()?
            }
        };
        world.add_component(entity, ShadowCaster2D { shape });
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut t = acacia_binary::Table::new();
        t.insert("Shape".into(), acacia_binary::Value::Array(Vec::new()));
        Ok(acacia_binary::Value::Table(t))
    }));

    let mut cd = desc::component_descriptor!(
        desc::DescriptorKey::new(DESCRIPTOR_KEY).unwrap(),
        SCHEMA_NAME,
        SCHEMA_NAME,
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires2D,
    );
    cd.fields.push(desc::field_descriptor!(
        "Shape",
        "Shape",
        desc::FieldType::Array {
            element: Box::new(desc::FieldType::Vec2),
        },
    ));

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        SCHEMA_NAME,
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
    use acacia_ecs::World;

    #[test]
    fn descriptor_round_trips_empty_shape() {
        let mut world = World::new();
        world.register_component::<ShadowCaster2D>("ShadowCaster2D");
        let mut registry = NodeComponentRegistry::new();
        register_shadowcaster2d_descriptor(&mut registry);

        let e = world.spawn();
        world.add_component(e, ShadowCaster2D::default());

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
            .unwrap()
            .unwrap();
        let loaded = world.spawn();
        (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

        let c2 = world.get_component::<ShadowCaster2D>(loaded).unwrap();
        assert!(c2.shape.is_empty());
    }

    #[test]
    fn descriptor_round_trips_polygon() {
        let mut world = World::new();
        world.register_component::<ShadowCaster2D>("ShadowCaster2D");
        let mut registry = NodeComponentRegistry::new();
        register_shadowcaster2d_descriptor(&mut registry);

        let shape = vec![
            Vec2::new(-1.0, -1.0),
            Vec2::new(1.0, -1.0),
            Vec2::new(0.0, 1.0),
        ];
        let e = world.spawn();
        world.add_component(
            e,
            ShadowCaster2D {
                shape: shape.clone(),
            },
        );

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
            .unwrap()
            .unwrap();
        let loaded = world.spawn();
        (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

        let c2 = world.get_component::<ShadowCaster2D>(loaded).unwrap();
        assert_eq!(c2.shape, shape);
    }
}
