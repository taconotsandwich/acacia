//! `NodeComponentDescriptor` registration for `AnimatedSpritePlayer`.
//!
//! Persists `Animation` (the bound clip handle) and `Speed`. The runtime
//! cursor (`time`, `playing`, `finished_pulse`) is **not** persisted —
//! editors save the intent to play, not the cursor. Users start playback
//! explicitly via `play()` once the scene loads.

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_loader::Handle;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use crate::animation::AnimatedSpritePlayer;
use crate::serde_helpers::{float_field, parse_asset_id_field};
use crate::sprite_asset::SpriteAnimation;

const SCHEMA_NAME: &str = "AnimatedSpritePlayer2D";
const DESCRIPTOR_KEY: &str = "acacia.sprite.AnimatedSpritePlayer2D";

pub fn register_animated_sprite_player_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(SCHEMA_NAME).is_some() {
        return;
    }

    let type_id = ComponentTypeId::of::<AnimatedSpritePlayer>();

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let p = world.get_component::<AnimatedSpritePlayer>(entity)?;
        let mut t = toml::map::Map::new();
        t.insert(
            "Animation".into(),
            toml::Value::String(p.animation().id().to_string()),
        );
        t.insert("Speed".into(), toml::Value::Float(p.speed() as f64));
        Some(toml::Value::Table(t))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let t = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: SCHEMA_NAME.to_string(),
                message: "expected TOML table".to_string(),
            })?;
        let animation = parse_asset_id_field(SCHEMA_NAME, t, "Animation", AssetId::NIL)?;
        let speed = float_field(SCHEMA_NAME, t, "Speed", 1.0)?;
        let mut player = AnimatedSpritePlayer::new(Handle::<SpriteAnimation>::new(animation));
        player.set_speed(speed);
        world.add_component(entity, player);
        Ok(())
    });

    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut t = toml::map::Map::new();
        t.insert(
            "Animation".into(),
            toml::Value::String(AssetId::NIL.to_string()),
        );
        t.insert("Speed".into(), toml::Value::Float(1.0));
        toml::Value::Table(t)
    }));

    let mut cd = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new(DESCRIPTOR_KEY).unwrap(),
        SCHEMA_NAME,
        "Animated Sprite Player",
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
    );
    cd.fields.push(desc::FieldDescriptor::new(
        "Animation",
        "Animation",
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
        world.register_component::<AnimatedSpritePlayer>("AnimatedSpritePlayer2D");
        let mut registry = NodeComponentRegistry::new();
        register_animated_sprite_player_descriptor(&mut registry);

        let anim_id = AssetId::new();
        let e = world.spawn();
        let mut p = AnimatedSpritePlayer::new(Handle::<SpriteAnimation>::new(anim_id));
        p.set_speed(2.0);
        world.add_component(e, p);

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let v = (d.serialize_fn)(&world, e).unwrap();

        let loaded = world.spawn();
        (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

        let p2 = world.get_component::<AnimatedSpritePlayer>(loaded).unwrap();
        assert_eq!(p2.animation().id(), anim_id);
        assert_eq!(p2.speed(), 2.0);
        // Runtime cursor is reset on deserialize.
        assert_eq!(p2.time(), 0.0);
        assert!(!p2.is_playing());
    }
}
