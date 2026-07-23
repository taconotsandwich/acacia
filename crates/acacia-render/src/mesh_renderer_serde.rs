use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use crate::components::{MaterialId, MeshRenderer};

pub fn register_mesh_renderer_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name: &'static str = "MeshRenderer3D";
    let type_id = ComponentTypeId::of::<MeshRenderer>();

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(renderer) = world.get_component::<MeshRenderer>(entity) else {
            return Ok(None);
        };
        let mut table = acacia_binary::Table::new();
        table.insert(
            "Material".to_string(),
            acacia_binary::Value::String(renderer.material.0.to_string()),
        );
        table.insert(
            "Enabled".to_string(),
            acacia_binary::Value::Boolean(renderer.enabled),
        );
        table.insert(
            "SortLayer".to_string(),
            acacia_binary::Value::Integer(renderer.sort_layer as i64),
        );
        table.insert(
            "SortOrder".to_string(),
            acacia_binary::Value::Integer(renderer.sort_order as i64),
        );
        table.insert(
            "CastsShadows".to_string(),
            acacia_binary::Value::Boolean(renderer.casts_shadows),
        );
        Ok(Some(acacia_binary::Value::Table(table)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(move |world, entity, value| {
        let table = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: schema_name.to_string(),
                message: "expected value table".to_string(),
            })?;

        let renderer = MeshRenderer {
            material: MaterialId(parse_asset_id_field(
                schema_name,
                table,
                "Material",
                AssetId::NIL,
            )?),
            enabled: bool_field(schema_name, table, "Enabled", true)?,
            sort_layer: integer_field(schema_name, table, "SortLayer", 0, u8::MAX as i64)? as u8,
            sort_order: integer_field(schema_name, table, "SortOrder", 0, u16::MAX as i64)? as u16,
            casts_shadows: bool_field(schema_name, table, "CastsShadows", true)?,
        };
        world.add_component(entity, renderer);
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let mut default_table = acacia_binary::Table::new();
    #[cfg(any(feature = "authoring", test))]
    default_table.insert("Enabled".to_string(), acacia_binary::Value::Boolean(true));
    #[cfg(any(feature = "authoring", test))]
    default_table.insert(
        "Material".to_string(),
        acacia_binary::Value::String(AssetId::NIL.to_string()),
    );
    #[cfg(any(feature = "authoring", test))]
    default_table.insert("SortLayer".to_string(), acacia_binary::Value::Integer(0));
    #[cfg(any(feature = "authoring", test))]
    default_table.insert("SortOrder".to_string(), acacia_binary::Value::Integer(0));
    #[cfg(any(feature = "authoring", test))]
    default_table.insert(
        "CastsShadows".to_string(),
        acacia_binary::Value::Boolean(true),
    );
    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(move || {
        Ok(acacia_binary::Value::Table(default_table.clone()))
    }));

    let mut component_descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.render3d.MeshRenderer3D").unwrap(),
        schema_name,
        schema_name,
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    );
    component_descriptor.fields.push(desc::field_descriptor!(
        "Material",
        "Material",
        desc::FieldType::AssetRef { asset_type: None },
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "Enabled",
        "Enabled",
        desc::FieldType::Bool,
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "SortLayer",
        "Sort Layer",
        desc::FieldType::U32,
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "SortOrder",
        "Sort Order",
        desc::FieldType::U32,
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "CastsShadows",
        "Casts Shadows",
        desc::FieldType::Bool,
    ));

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        component_descriptor,
        type_id,
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(serialize_fn, default_fn);
    registry.register_custom(descriptor);
}

fn parse_asset_id_field(
    component: &'static str,
    table: &acacia_binary::Table,
    name: &str,
    default: AssetId,
) -> Result<AssetId, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    let Some(text) = value.as_str() else {
        return Err(NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: format!("field '{name}' must be an asset id string"),
        });
    };
    text.parse::<AssetId>()
        .map_err(|err| NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: format!("field '{name}' must be a valid asset id: {err}"),
        })
}

fn bool_field(
    component: &'static str,
    table: &acacia_binary::Table,
    name: &str,
    default: bool,
) -> Result<bool, NodeError> {
    match table.get(name) {
        Some(acacia_binary::Value::Boolean(value)) => Ok(*value),
        Some(_) => Err(NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: format!("field '{name}' must be a boolean"),
        }),
        None => Ok(default),
    }
}

fn integer_field(
    component: &'static str,
    table: &acacia_binary::Table,
    name: &str,
    default: i64,
    max: i64,
) -> Result<i64, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    let Some(value) = value.as_integer() else {
        return Err(NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: format!("field '{name}' must be an integer"),
        });
    };
    if !(0..=max).contains(&value) {
        return Err(NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: format!("field '{name}' must be between 0 and {max}"),
        });
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;

    #[test]
    fn mesh_renderer_descriptor_round_trips_runtime_component() {
        let mut world = World::new();
        world.register_component::<MeshRenderer>("MeshRenderer3D");
        let mut registry = NodeComponentRegistry::new();
        register_mesh_renderer_descriptor(&mut registry);

        let material = AssetId::new();
        let entity = world.spawn();
        world.add_component(
            entity,
            MeshRenderer {
                material: MaterialId(material),
                enabled: false,
                sort_layer: 3,
                sort_order: 42,
                casts_shadows: false,
            },
        );

        let descriptor = registry.get_by_name("MeshRenderer3D").unwrap();
        let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
            .unwrap()
            .expect("MeshRenderer3D is present");

        let loaded = world.spawn();
        (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

        let renderer = world.get_component::<MeshRenderer>(loaded).unwrap();
        assert_eq!(renderer.material.0, material);
        assert!(!renderer.enabled);
        assert_eq!(renderer.sort_layer, 3);
        assert_eq!(renderer.sort_order, 42);
        assert!(!renderer.casts_shadows);
    }

    #[test]
    fn mesh_renderer_descriptor_rejects_integer_bool() {
        let mut world = World::new();
        world.register_component::<MeshRenderer>("MeshRenderer3D");
        let mut registry = NodeComponentRegistry::new();
        register_mesh_renderer_descriptor(&mut registry);

        let entity = world.spawn();
        let descriptor = registry.get_by_name("MeshRenderer3D").unwrap();
        let mut table = acacia_binary::Table::new();
        table.insert("Enabled".into(), acacia_binary::Value::Integer(1));

        let result =
            (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table));

        assert!(result.is_err());
        assert!(world.get_component::<MeshRenderer>(entity).is_none());
    }
}
