use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_loader::Handle;
use acacia_mesh::Mesh;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use crate::components::MeshFilter;

pub fn register_mesh_filter_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name: &'static str = "MeshFilter3D";
    let type_id = ComponentTypeId::of::<MeshFilter>();

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let filter = world.get_component::<MeshFilter>(entity)?;
        let mut table = acacia_binary::Table::new();
        table.insert(
            "Mesh".to_string(),
            acacia_binary::Value::String(filter.mesh.id().to_string()),
        );
        Some(acacia_binary::Value::Table(table))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(move |world, entity, value| {
        let table = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: schema_name.to_string(),
                message: "expected value table".to_string(),
            })?;

        let mesh = parse_asset_id_field(schema_name, table, "Mesh", AssetId::NIL)?;
        world.add_component(
            entity,
            MeshFilter {
                mesh: Handle::<Mesh>::new(mesh),
                lod_meshes: Vec::new(),
            },
        );
        Ok(())
    });

    let mut default_table = acacia_binary::Table::new();
    default_table.insert(
        "Mesh".to_string(),
        acacia_binary::Value::String(AssetId::NIL.to_string()),
    );
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(move || {
        acacia_binary::Value::Table(default_table.clone())
    }));

    let mut component_descriptor = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new("acacia.render3d.MeshFilter3D").unwrap(),
        schema_name,
        schema_name,
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    );
    component_descriptor.fields.push(desc::FieldDescriptor::new(
        "Mesh",
        "Mesh",
        desc::FieldType::AssetRef { asset_type: None },
    ));

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        component_descriptor,
        type_id,
        serialize_fn,
        deserialize_fn,
        default_fn,
        Vec::new(),
    ));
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

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;

    #[test]
    fn mesh_filter_descriptor_writes_runtime_component() {
        let mut world = World::new();
        world.register_component::<MeshFilter>("MeshFilter3D");
        let mut registry = NodeComponentRegistry::new();
        register_mesh_filter_descriptor(&mut registry);

        let mesh = AssetId::new();
        let entity = world.spawn();
        let descriptor = registry.get_by_name("MeshFilter3D").unwrap();
        let mut table = acacia_binary::Table::new();
        table.insert(
            "Mesh".into(),
            acacia_binary::Value::String(mesh.to_string()),
        );

        (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table))
            .unwrap();

        let filter = world.get_component::<MeshFilter>(entity).unwrap();
        assert_eq!(filter.mesh.id(), mesh);
    }
}
