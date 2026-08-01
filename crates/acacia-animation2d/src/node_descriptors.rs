//! `NodeComponentDescriptor` registration for `Animator2D`.
//!
//! Persists `Clip` (the bound clip handle) and `Speed`. The runtime
//! cursor (`time`, `playing`, `finished_pulse`) is **not** persisted —
//! editors save the intent to play, not the cursor. Users start playback
//! explicitly via `play()` once the scene loads.

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_loader::Handle;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};
use acacia_render2d::serde_helpers::{float_field, parse_asset_id_field};

use crate::animator::Animator2D;
use crate::clip::AnimationClip2D;

const SCHEMA_NAME: &str = "Animator2D";
const DESCRIPTOR_KEY: &str = "acacia.animation.Animator2D";

pub fn register_animator2d_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(SCHEMA_NAME).is_some() {
        return;
    }

    let type_id = ComponentTypeId::of::<Animator2D>();

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let t = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: SCHEMA_NAME.to_string(),
                message: "expected value table".to_string(),
            })?;
        let animation = parse_asset_id_field(SCHEMA_NAME, t, "Clip", AssetId::NIL)?;
        let speed = float_field(SCHEMA_NAME, t, "Speed", 1.0)?;
        let mut player = Animator2D::new(Handle::<AnimationClip2D>::new(animation));
        player.set_speed(speed);
        world.add_component(entity, player);
        Ok(())
    });

    let mut component = desc::component_descriptor!(
        desc::DescriptorKey::new(DESCRIPTOR_KEY).unwrap(),
        SCHEMA_NAME,
        "Animator2D",
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires2D,
    );
    component.fields.push(desc::field_descriptor!(
        "Clip",
        "Clip",
        desc::FieldType::AssetRef { asset_type: None },
    ));
    component.fields.push(desc::field_descriptor!(
        "Speed",
        "Speed",
        desc::FieldType::F32,
    ));
    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        SCHEMA_NAME,
        component,
        type_id,
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = {
        let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
            let Some(player) = world.get_component::<Animator2D>(entity) else {
                return Ok(None);
            };
            let mut table = acacia_binary::Table::new();
            table.insert(
                "Clip".into(),
                acacia_binary::Value::String(player.animation().id().to_string()),
            );
            table.insert(
                "Speed".into(),
                acacia_binary::Value::Float(player.speed() as f64),
            );
            Ok(Some(acacia_binary::Value::Table(table)))
        });
        let default_fn: acacia_node::DefaultFn = Arc::new(|| {
            let mut table = acacia_binary::Table::new();
            table.insert(
                "Clip".into(),
                acacia_binary::Value::String(AssetId::NIL.to_string()),
            );
            table.insert("Speed".into(), acacia_binary::Value::Float(1.0));
            Ok(acacia_binary::Value::Table(table))
        });
        descriptor.with_authoring(serialize_fn, Some(default_fn))
    };
    registry.register_custom(descriptor);
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;

    #[test]
    fn descriptor_round_trips() {
        let mut world = World::new();
        world.register_component::<Animator2D>("Animator2D");
        let mut registry = NodeComponentRegistry::new();
        register_animator2d_descriptor(&mut registry);

        let anim_id = AssetId::new();
        let e = world.spawn();
        let mut p = Animator2D::new(Handle::<AnimationClip2D>::new(anim_id));
        p.set_speed(2.0);
        world.add_component(e, p);

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
            .unwrap()
            .unwrap();

        let loaded = world.spawn();
        (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

        let p2 = world.get_component::<Animator2D>(loaded).unwrap();
        assert_eq!(p2.animation().id(), anim_id);
        assert_eq!(p2.speed(), 2.0);
        // Runtime cursor is reset on deserialize.
        assert_eq!(p2.time(), 0.0);
        assert!(!p2.is_playing());
    }
}
