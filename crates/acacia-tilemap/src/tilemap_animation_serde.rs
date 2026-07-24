use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_loader::Handle;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};
use acacia_render2d::serde_helpers::field_error;

use crate::{TilemapAnimationClip, TilemapAnimator};

const SCHEMA_NAME: &str = "TilemapAnimator";
const DESCRIPTOR_KEY: &str = "acacia.render2d.TilemapAnimator";
const FIELDS: [&str; 3] = ["Clip", "Speed", "Autoplay"];

pub fn register_tilemap_animator_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(SCHEMA_NAME).is_some() {
        return;
    }

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(animator) = world.get_component::<TilemapAnimator>(entity) else {
            return Ok(None);
        };
        let mut table = acacia_binary::Table::new();
        table.insert(
            "Clip".into(),
            acacia_binary::Value::String(animator.clip().id().to_string()),
        );
        table.insert(
            "Speed".into(),
            acacia_binary::Value::Float(animator.speed() as f64),
        );
        table.insert(
            "Autoplay".into(),
            acacia_binary::Value::Boolean(animator.autoplay()),
        );
        Ok(Some(acacia_binary::Value::Table(table)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let table = value
            .as_table()
            .ok_or_else(|| component_error("expected value table"))?;
        if let Some(unknown) = table.keys().find(|key| !FIELDS.contains(&key.as_str())) {
            return Err(component_error(format!("unknown field '{unknown}'")));
        }
        let clip_id = required_asset_id(table, "Clip")?;
        let speed = required_speed(table)?;
        let autoplay = required_bool(table, "Autoplay")?;
        let clip = match world.get_resource::<acacia_loader::AssetServer>() {
            Some(server) if clip_id != AssetId::NIL => server.load::<TilemapAnimationClip>(clip_id),
            _ => Handle::<TilemapAnimationClip>::new(clip_id),
        };
        let mut animator = TilemapAnimator::new(clip);
        animator.set_speed(speed);
        animator.set_autoplay(autoplay);
        world.add_component(entity, animator);
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut table = acacia_binary::Table::new();
        table.insert(
            "Clip".into(),
            acacia_binary::Value::String(AssetId::NIL.to_string()),
        );
        table.insert("Speed".into(), acacia_binary::Value::Float(1.0));
        table.insert("Autoplay".into(), acacia_binary::Value::Boolean(false));
        Ok(acacia_binary::Value::Table(table))
    }));

    let authoring_descriptor = {
        let mut descriptor = desc::component_descriptor!(
            desc::DescriptorKey::new(DESCRIPTOR_KEY).unwrap(),
            SCHEMA_NAME,
            "Tilemap Animator",
            desc::ComponentCategory::Rendering,
            desc::ComponentClassification::authoring(),
            desc::ComponentDimension::Requires2D,
        );
        descriptor.fields.push(desc::field_descriptor!(
            "Clip",
            "Clip",
            desc::FieldType::AssetRef { asset_type: None },
        ));
        descriptor.fields.push(desc::field_descriptor!(
            "Speed",
            "Speed",
            desc::FieldType::F32,
        ));
        descriptor.fields.push(desc::field_descriptor!(
            "Autoplay",
            "Autoplay",
            desc::FieldType::Bool,
        ));
        descriptor
    };

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        SCHEMA_NAME,
        authoring_descriptor,
        ComponentTypeId::of::<TilemapAnimator>(),
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(serialize_fn, default_fn);
    registry.register_custom(descriptor);
}

fn required_asset_id(table: &acacia_binary::Table, field: &str) -> Result<AssetId, NodeError> {
    let value = table
        .get(field)
        .ok_or_else(|| field_error(SCHEMA_NAME, field, "is required"))?;
    let text = value
        .as_str()
        .ok_or_else(|| field_error(SCHEMA_NAME, field, "must be an asset id string"))?;
    text.parse()
        .map_err(|error| field_error(SCHEMA_NAME, field, format!("is invalid: {error}")))
}

fn required_speed(table: &acacia_binary::Table) -> Result<f32, NodeError> {
    let value = table
        .get("Speed")
        .ok_or_else(|| field_error(SCHEMA_NAME, "Speed", "is required"))?;
    let speed = value
        .as_float()
        .map(|value| value as f32)
        .or_else(|| value.as_integer().map(|value| value as f32))
        .ok_or_else(|| field_error(SCHEMA_NAME, "Speed", "must be a float"))?;
    if !speed.is_finite() {
        return Err(field_error(SCHEMA_NAME, "Speed", "must be finite"));
    }
    Ok(speed)
}

fn required_bool(table: &acacia_binary::Table, field: &str) -> Result<bool, NodeError> {
    table
        .get(field)
        .ok_or_else(|| field_error(SCHEMA_NAME, field, "is required"))?
        .as_bool()
        .ok_or_else(|| field_error(SCHEMA_NAME, field, "must be a boolean"))
}

fn component_error(message: impl Into<String>) -> NodeError {
    NodeError::ComponentDeserialize {
        component: SCHEMA_NAME.to_string(),
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;

    fn registry() -> NodeComponentRegistry {
        let mut registry = NodeComponentRegistry::new();
        register_tilemap_animator_descriptor(&mut registry);
        registry
    }

    #[test]
    fn descriptor_round_trips_all_authored_fields() {
        let mut world = World::new();
        world.register_component::<TilemapAnimator>(SCHEMA_NAME);
        let registry = registry();
        let clip_id = AssetId::new();
        let mut animator = TilemapAnimator::new(Handle::new(clip_id));
        animator.set_speed(1.5);
        animator.set_autoplay(true);
        let source = world.spawn();
        world.add_component(source, animator);

        let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();
        let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, source)
            .unwrap()
            .unwrap();
        let loaded = world.spawn();
        (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();
        let animator = world.get_component::<TilemapAnimator>(loaded).unwrap();
        assert_eq!(animator.clip().id(), clip_id);
        assert_eq!(animator.speed(), 1.5);
        assert!(animator.autoplay());
        assert!(animator.is_playing());
    }

    #[test]
    fn descriptor_requires_every_field_and_rejects_unknown_fields() {
        let mut world = World::new();
        world.register_component::<TilemapAnimator>(SCHEMA_NAME);
        let registry = registry();
        let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();
        let mut table = acacia_binary::Table::new();
        table.insert(
            "Clip".into(),
            acacia_binary::Value::String(AssetId::new().to_string()),
        );
        table.insert("Speed".into(), acacia_binary::Value::Float(1.0));
        let entity = world.spawn();
        assert!((descriptor.deserialize_fn)(
            &mut world,
            entity,
            &acacia_binary::Value::Table(table.clone())
        )
        .is_err());

        table.insert("Autoplay".into(), acacia_binary::Value::Boolean(false));
        table.insert(
            "Mode".into(),
            acacia_binary::Value::String("unsupported".into()),
        );
        assert!((descriptor.deserialize_fn)(
            &mut world,
            entity,
            &acacia_binary::Value::Table(table)
        )
        .is_err());
    }
}
