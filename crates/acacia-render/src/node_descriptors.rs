use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use crate::components::BillboardRenderer;
use crate::decal::{Decal, DecalChannels};
use crate::light::{DirectionalLight, PointLight, SpotLight};
use crate::skinned_mesh::SkinnedMeshRenderer;

pub fn register_skinned_mesh_renderer_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name: &'static str = "SkinnedMeshRenderer3D";
    let type_id = ComponentTypeId::of::<SkinnedMeshRenderer>();
    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = std::sync::Arc::new(|world, entity| {
        Ok(world
            .get_component::<SkinnedMeshRenderer>(entity)
            .map(|_| acacia_binary::Value::Table(acacia_binary::Table::new())))
    });
    let deserialize_fn: acacia_node::DeserializeFn =
        std::sync::Arc::new(move |world, entity, value| {
            if !value.is_table() {
                return Err(NodeError::ComponentDeserialize {
                    component: schema_name.to_string(),
                    message: "expected value table".to_string(),
                });
            }
            world.add_component(entity, SkinnedMeshRenderer::default());
            Ok(())
        });
    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(std::sync::Arc::new(|| {
        Ok(acacia_binary::Value::Table(acacia_binary::Table::new()))
    }));

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        render_descriptor("SkinnedMeshRenderer3D", "Skinned Mesh Renderer", Vec::new()),
        type_id,
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(serialize_fn, default_fn);
    registry.register_custom(descriptor);
}

pub fn register_billboard_renderer_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<BillboardRenderer>(
        "BillboardRenderer3D",
        render_descriptor(
            "BillboardRenderer3D",
            "Billboard Renderer",
            vec![
                asset_ref_field("material", "Material"),
                field("enabled", "Enabled", desc::FieldType::Bool),
                field("size", "Size", desc::FieldType::Vec2),
                field("sort_layer", "Sort Layer", desc::FieldType::U32),
                field("sort_order", "Sort Order", desc::FieldType::U32),
            ],
        ),
    );
}

pub fn register_decal_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name: &'static str = "Decal3D";
    let type_id = ComponentTypeId::of::<Decal>();

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(decal) = world.get_component::<Decal>(entity) else {
            return Ok(None);
        };
        let mut table = acacia_binary::Table::new();
        table.insert(
            "material".to_string(),
            acacia_binary::Value::String(decal.material.to_string()),
        );
        table.insert(
            "enabled".to_string(),
            acacia_binary::Value::Boolean(decal.enabled),
        );
        table.insert(
            "priority".to_string(),
            acacia_binary::Value::Integer(decal.priority as i64),
        );
        table.insert(
            "layer_mask".to_string(),
            acacia_binary::Value::Integer(decal.layer_mask as i64),
        );
        table.insert(
            "channels".to_string(),
            acacia_binary::Value::Integer(decal.channels.bits() as i64),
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

        let material = parse_asset_id_field(schema_name, table, "material", AssetId::NIL)?;
        let enabled = bool_field(schema_name, table, "enabled", true)?;
        let priority = integer_field(
            schema_name,
            table,
            "priority",
            0,
            i32::MIN as i64,
            i32::MAX as i64,
        )? as i32;
        let layer_mask = integer_field(
            schema_name,
            table,
            "layer_mask",
            u32::MAX as i64,
            0,
            u32::MAX as i64,
        )? as u32;
        let channels = integer_field(schema_name, table, "channels", 7, 0, u8::MAX as i64)? as u8;

        world.add_component(
            entity,
            Decal {
                material,
                enabled,
                priority,
                layer_mask,
                channels: DecalChannels::from_bits(channels),
            },
        );
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let mut default_table = acacia_binary::Table::new();
    #[cfg(any(feature = "authoring", test))]
    default_table.insert(
        "material".to_string(),
        acacia_binary::Value::String(AssetId::NIL.to_string()),
    );
    #[cfg(any(feature = "authoring", test))]
    default_table.insert("enabled".to_string(), acacia_binary::Value::Boolean(true));
    #[cfg(any(feature = "authoring", test))]
    default_table.insert("priority".to_string(), acacia_binary::Value::Integer(0));
    #[cfg(any(feature = "authoring", test))]
    default_table.insert(
        "layer_mask".to_string(),
        acacia_binary::Value::Integer(u32::MAX as i64),
    );
    #[cfg(any(feature = "authoring", test))]
    default_table.insert(
        "channels".to_string(),
        acacia_binary::Value::Integer(DecalChannels::ALL.bits() as i64),
    );
    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(move || {
        Ok(acacia_binary::Value::Table(default_table.clone()))
    }));

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        render_descriptor(
            "Decal3D",
            "Decal",
            vec![
                asset_ref_field("material", "Material"),
                field("enabled", "Enabled", desc::FieldType::Bool),
                field("priority", "Priority", desc::FieldType::I32),
                field("layer_mask", "Layer Mask", desc::FieldType::U32),
                field("channels", "Channels", desc::FieldType::U32),
            ],
        ),
        type_id,
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(serialize_fn, default_fn);
    registry.register_custom(descriptor);
}

pub fn register_directional_light_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<DirectionalLight>(
        "DirectionalLight3D",
        render_descriptor(
            "DirectionalLight3D",
            "Directional Light",
            vec![
                field("color", "Color", desc::FieldType::Color),
                field("intensity", "Intensity", desc::FieldType::F32),
                field("enabled", "Enabled", desc::FieldType::Bool),
            ],
        ),
    );
}

pub fn register_point_light_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<PointLight>(
        "PointLight3D",
        render_descriptor(
            "PointLight3D",
            "Point Light",
            vec![
                field("color", "Color", desc::FieldType::Color),
                field("intensity", "Intensity", desc::FieldType::F32),
                field("range", "Range", desc::FieldType::F32),
                field("enabled", "Enabled", desc::FieldType::Bool),
            ],
        ),
    );
}

pub fn register_spot_light_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<SpotLight>(
        "SpotLight3D",
        render_descriptor(
            "SpotLight3D",
            "Spot Light",
            vec![
                field("color", "Color", desc::FieldType::Color),
                field("intensity", "Intensity", desc::FieldType::F32),
                field("range", "Range", desc::FieldType::F32),
                field("inner_angle", "Inner Angle", desc::FieldType::F32),
                field("outer_angle", "Outer Angle", desc::FieldType::F32),
                field("enabled", "Enabled", desc::FieldType::Bool),
            ],
        ),
    );
}

fn render_descriptor(
    name: &'static str,
    _display_name: &'static str,
    fields: Vec<desc::FieldDescriptor>,
) -> desc::ComponentDescriptor {
    #[cfg(feature = "authoring")]
    let _display_name = dimensioned_component_display_name(name, _display_name);
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new(format!("acacia.render3d.{name}")).unwrap(),
        name,
        _display_name,
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        // Every 3D-render component (mesh / skinned-mesh / billboard / decal /
        // lights) needs a world position, so it requires a 3D node.
        desc::ComponentDimension::Requires3D,
    );
    descriptor.fields = fields;
    descriptor
}

#[cfg(feature = "authoring")]
fn dimensioned_component_display_name(
    name: &'static str,
    display_name: &'static str,
) -> &'static str {
    if name.ends_with("2D") || name.ends_with("3D") {
        name
    } else {
        display_name
    }
}

fn field(
    name: &'static str,
    _display_name: &'static str,
    ty: desc::FieldType,
) -> desc::FieldDescriptor {
    desc::field_descriptor!(name, _display_name, ty)
}

fn asset_ref_field(name: &'static str, display_name: &'static str) -> desc::FieldDescriptor {
    field(
        name,
        display_name,
        desc::FieldType::AssetRef { asset_type: None },
    )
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
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    value
        .as_bool()
        .ok_or_else(|| NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: format!("field '{name}' must be a bool"),
        })
}

fn integer_field(
    component: &'static str,
    table: &acacia_binary::Table,
    name: &str,
    default: i64,
    min: i64,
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
    if value < min || value > max {
        return Err(NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: format!("field '{name}' must be in range {min}..={max}"),
        });
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;

    #[test]
    fn decal_descriptor_round_trips_runtime_component() {
        let mut world = World::new();
        world.register_component::<Decal>("Decal3D");
        let mut registry = NodeComponentRegistry::new();
        register_decal_descriptor(&mut registry);

        let material = AssetId::new();
        let entity = world.spawn();
        let descriptor = registry.get_by_name("Decal3D").unwrap();
        let mut table = acacia_binary::Table::new();
        table.insert(
            "material".into(),
            acacia_binary::Value::String(material.to_string()),
        );
        table.insert("priority".into(), acacia_binary::Value::Integer(3));
        table.insert("layer_mask".into(), acacia_binary::Value::Integer(0b101));
        table.insert("channels".into(), acacia_binary::Value::Integer(0b011));

        (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table))
            .unwrap();

        let decal = world.get_component::<Decal>(entity).unwrap();
        assert_eq!(decal.material, material);
        assert_eq!(decal.priority, 3);
        assert_eq!(decal.layer_mask, 0b101);
        assert_eq!(
            decal.channels,
            DecalChannels::ALBEDO | DecalChannels::NORMAL
        );

        let serialized = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
            .unwrap()
            .expect("Decal3D is present");
        let serialized = serialized.as_table().unwrap();
        let material_text = material.to_string();
        assert_eq!(
            serialized
                .get("material")
                .and_then(acacia_binary::Value::as_str),
            Some(material_text.as_str())
        );
        assert_eq!(
            serialized
                .get("channels")
                .and_then(acacia_binary::Value::as_integer),
            Some(0b011)
        );
    }

    #[test]
    fn decal_descriptor_uses_render_descriptor_key() {
        let mut registry = NodeComponentRegistry::new();
        register_decal_descriptor(&mut registry);

        let key = desc::DescriptorKey::new("acacia.render3d.Decal3D").unwrap();
        assert!(registry.get_by_descriptor_key(&key).is_some());
    }

    #[test]
    fn light_descriptors_use_render3d_keys() {
        let mut registry = NodeComponentRegistry::new();
        register_directional_light_descriptor(&mut registry);
        register_point_light_descriptor(&mut registry);
        register_spot_light_descriptor(&mut registry);

        for key in [
            "acacia.render3d.DirectionalLight3D",
            "acacia.render3d.PointLight3D",
            "acacia.render3d.SpotLight3D",
        ] {
            let key = desc::DescriptorKey::new(key).unwrap();
            assert!(registry.get_by_descriptor_key(&key).is_some());
        }
    }
}
