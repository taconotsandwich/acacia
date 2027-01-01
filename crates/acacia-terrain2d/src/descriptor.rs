use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_core::{Color, ComponentTypeId};
use acacia_loader::AssetServer;
use acacia_node::node_component::group_key;
use acacia_node::{
    DescriptorField, DescriptorFieldGroup, NodeComponent, NodeComponentDescriptor, NodeComponentRegistry, NodeError,
};

use super::Terrain2D;

pub(super) use super::point_values::PointValues;

pub(super) struct ColorKeys;

impl DescriptorFieldGroup for ColorKeys {
    type Value = Color;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        ["R", "G", "B", "A"]
            .into_iter()
            .map(|channel| {
                desc::field_descriptor!(
                    format!("{field}{channel}"),
                    format!("{_display} {channel}"),
                    desc::FieldType::F32,
                )
            })
            .collect()
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        for (channel, value) in ["R", "G", "B", "A"]
            .into_iter()
            .zip([value.r(), value.g(), value.b(), value.a()])
        {
            table.insert(format!("{field}{channel}"), value.encode_field());
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        Color::try_new(
            group_key(component, &format!("{field}R"), table, 1.0)?,
            group_key(component, &format!("{field}G"), table, 1.0)?,
            group_key(component, &format!("{field}B"), table, 1.0)?,
            group_key(component, &format!("{field}A"), table, 1.0)?,
        )
        .ok_or_else(|| acacia_node::node_component::field_error(component, field, "must have channels in 0..=1"))
    }
}

pub fn register_terrain_2d_descriptor(registry: &mut NodeComponentRegistry) {
    let deserialize = Arc::new(|world: &mut acacia_ecs::World, entity, value: &Value| {
        let mut terrain = Terrain2D::decode_component(value)?;
        terrain
            .validate_fields()
            .map_err(|error| acacia_node::node_component::field_error("Terrain2D", "settings", error.to_string()))?;
        if terrain.profile.id() != acacia_core::AssetId::NIL
            && let Some(server) = world.get_resource::<AssetServer>()
        {
            terrain.profile = server.load(terrain.profile.id());
        }
        world.add_component(entity, terrain);
        Ok(())
    });
    let registration = NodeComponentDescriptor::with_component_descriptor(
        Terrain2D::COMPONENT_NAME,
        Terrain2D::component_descriptor(),
        ComponentTypeId::of::<Terrain2D>(),
        deserialize,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let registration = acacia_node::node_component::with_authoring_codecs::<Terrain2D>(registration);
    registry.register_custom(registration);
}
