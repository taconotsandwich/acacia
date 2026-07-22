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

use crate::animation::Animator2D;
use crate::serde_helpers::{float_field, parse_asset_id_field};
use crate::sprite_asset::AnimationClip2D;

const SCHEMA_NAME: &str = "Animator2D";
const DESCRIPTOR_KEY: &str = "acacia.render2d.Animator2D";

pub fn register_animator2d_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(SCHEMA_NAME).is_some() {
        return;
    }

    let type_id = ComponentTypeId::of::<Animator2D>();

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let p = world.get_component::<Animator2D>(entity)?;
        let mut t = acacia_binary::Table::new();
        t.insert(
            "Clip".into(),
            acacia_binary::Value::String(p.animation().id().to_string()),
        );
        t.insert(
            "Speed".into(),
            acacia_binary::Value::Float(p.speed() as f64),
        );
        Some(acacia_binary::Value::Table(t))
    });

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

    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut t = acacia_binary::Table::new();
        t.insert(
            "Clip".into(),
            acacia_binary::Value::String(AssetId::NIL.to_string()),
        );
        t.insert("Speed".into(), acacia_binary::Value::Float(1.0));
        acacia_binary::Value::Table(t)
    }));

    let mut cd = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new(DESCRIPTOR_KEY).unwrap(),
        SCHEMA_NAME,
        "Animator2D",
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires2D,
    );
    cd.fields.push(desc::FieldDescriptor::new(
        "Clip",
        "Clip",
        desc::FieldType::AssetRef { asset_type: None },
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "Speed",
        "Speed",
        desc::FieldType::F32,
    ));

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        SCHEMA_NAME,
        cd,
        type_id,
        serialize_fn,
        deserialize_fn,
        default_fn,
        Vec::new(),
    ));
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
        let v = (d.serialize_fn)(&world, e).unwrap();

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
