//! `NodeComponentDescriptor` registration for `SpriteRenderer2D`.
//!
//! value representation: individual scalar fields per the project convention.
//! Flag bits are serialized as four `Bool` fields (`Visible`, `FlipX`,
//! `FlipY`, `UseAssetPivot`) so editor TOML is human-readable.

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_loader::Handle;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};
use glam::Vec2;

use crate::renderer::{
    SpriteRenderer2D, SpriteRendererFlags, FLAG_FLIP_X, FLAG_FLIP_Y, FLAG_USE_ASSET_PIVOT,
    FLAG_VISIBLE,
};
use crate::serde_helpers::{bool_field, float_field, int_field, parse_asset_id_field};
use crate::sprite_asset::Sprite;

const SCHEMA_NAME: &str = "SpriteRenderer2D";
const DESCRIPTOR_KEY: &str = "acacia.render2d.SpriteRenderer2D";

pub fn register_sprite_renderer_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(SCHEMA_NAME).is_some() {
        return;
    }

    let type_id = ComponentTypeId::of::<SpriteRenderer2D>();

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(r) = world.get_component::<SpriteRenderer2D>(entity) else {
            return Ok(None);
        };
        let mut t = acacia_binary::Table::new();
        t.insert(
            "Sprite".into(),
            acacia_binary::Value::String(r.sprite.id().to_string()),
        );
        t.insert(
            "PivotX".into(),
            acacia_binary::Value::Float(r.pivot.x as f64),
        );
        t.insert(
            "PivotY".into(),
            acacia_binary::Value::Float(r.pivot.y as f64),
        );
        t.insert(
            "ColorR".into(),
            acacia_binary::Value::Float(r.color[0] as f64),
        );
        t.insert(
            "ColorG".into(),
            acacia_binary::Value::Float(r.color[1] as f64),
        );
        t.insert(
            "ColorB".into(),
            acacia_binary::Value::Float(r.color[2] as f64),
        );
        t.insert(
            "ColorA".into(),
            acacia_binary::Value::Float(r.color[3] as f64),
        );
        t.insert(
            "SortLayer".into(),
            acacia_binary::Value::Integer(r.sort_layer as i64),
        );
        t.insert(
            "OrderInLayer".into(),
            acacia_binary::Value::Integer(r.order_in_layer as i64),
        );
        t.insert(
            "Visible".into(),
            acacia_binary::Value::Boolean(r.is_visible()),
        );
        t.insert("FlipX".into(), acacia_binary::Value::Boolean(r.flip_x()));
        t.insert("FlipY".into(), acacia_binary::Value::Boolean(r.flip_y()));
        t.insert(
            "UseAssetPivot".into(),
            acacia_binary::Value::Boolean(r.flags.get(FLAG_USE_ASSET_PIVOT)),
        );
        Ok(Some(acacia_binary::Value::Table(t)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let t = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: SCHEMA_NAME.to_string(),
                message: "expected value table".to_string(),
            })?;

        let sprite_id = parse_asset_id_field(SCHEMA_NAME, t, "Sprite", AssetId::NIL)?;
        let pivot = Vec2::new(
            float_field(SCHEMA_NAME, t, "PivotX", 0.5)?,
            float_field(SCHEMA_NAME, t, "PivotY", 0.5)?,
        );
        let color = [
            float_field(SCHEMA_NAME, t, "ColorR", 1.0)?,
            float_field(SCHEMA_NAME, t, "ColorG", 1.0)?,
            float_field(SCHEMA_NAME, t, "ColorB", 1.0)?,
            float_field(SCHEMA_NAME, t, "ColorA", 1.0)?,
        ];
        let sort_layer = int_field(SCHEMA_NAME, t, "SortLayer", 0, 0, u8::MAX as i64)? as u8;
        let order_in_layer = int_field(
            SCHEMA_NAME,
            t,
            "OrderInLayer",
            0,
            i16::MIN as i64,
            i16::MAX as i64,
        )? as i16;

        let visible = bool_field(SCHEMA_NAME, t, "Visible", true)?;
        let flip_x = bool_field(SCHEMA_NAME, t, "FlipX", false)?;
        let flip_y = bool_field(SCHEMA_NAME, t, "FlipY", false)?;
        let use_asset_pivot = bool_field(SCHEMA_NAME, t, "UseAssetPivot", true)?;

        let mut flags = SpriteRendererFlags(0);
        flags.set(FLAG_VISIBLE, visible);
        flags.set(FLAG_FLIP_X, flip_x);
        flags.set(FLAG_FLIP_Y, flip_y);
        flags.set(FLAG_USE_ASSET_PIVOT, use_asset_pivot);

        // Resolve the sprite handle through the `AssetServer` when present so
        // the asset (and its transitive dependencies — `TextureAtlas` and
        // `Image`) start loading. Falling back to a raw `Handle::new` when no
        // server is wired preserves the existing test fixtures that
        // hand-populate handles via `set_loaded`.
        let sprite = if sprite_id != AssetId::NIL {
            if let Some(server) = world.get_resource::<acacia_loader::AssetServer>() {
                server.load::<Sprite>(sprite_id)
            } else {
                Handle::<Sprite>::new(sprite_id)
            }
        } else {
            Handle::<Sprite>::new(sprite_id)
        };

        let renderer = SpriteRenderer2D {
            sprite,
            pivot,
            color,
            sort_layer,
            order_in_layer,
            flags,
        };
        world.add_component(entity, renderer);
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut t = acacia_binary::Table::new();
        t.insert(
            "Sprite".into(),
            acacia_binary::Value::String(AssetId::NIL.to_string()),
        );
        t.insert("PivotX".into(), acacia_binary::Value::Float(0.5));
        t.insert("PivotY".into(), acacia_binary::Value::Float(0.5));
        t.insert("ColorR".into(), acacia_binary::Value::Float(1.0));
        t.insert("ColorG".into(), acacia_binary::Value::Float(1.0));
        t.insert("ColorB".into(), acacia_binary::Value::Float(1.0));
        t.insert("ColorA".into(), acacia_binary::Value::Float(1.0));
        t.insert("SortLayer".into(), acacia_binary::Value::Integer(0));
        t.insert("OrderInLayer".into(), acacia_binary::Value::Integer(0));
        t.insert("Visible".into(), acacia_binary::Value::Boolean(true));
        t.insert("FlipX".into(), acacia_binary::Value::Boolean(false));
        t.insert("FlipY".into(), acacia_binary::Value::Boolean(false));
        t.insert("UseAssetPivot".into(), acacia_binary::Value::Boolean(true));
        Ok(acacia_binary::Value::Table(t))
    }));

    let cd = {
        let mut cd = desc::component_descriptor!(
            desc::DescriptorKey::new(DESCRIPTOR_KEY).unwrap(),
            SCHEMA_NAME,
            SCHEMA_NAME,
            desc::ComponentCategory::Rendering,
            desc::ComponentClassification::authoring(),
            desc::ComponentDimension::Requires2D,
        );
        cd.fields.push(desc::field_descriptor!(
            "Sprite",
            "Sprite",
            desc::FieldType::AssetRef { asset_type: None },
        ));
        cd.fields.push(desc::field_descriptor!(
            "PivotX",
            "Pivot X",
            desc::FieldType::F32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "PivotY",
            "Pivot Y",
            desc::FieldType::F32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "ColorR",
            "Color R",
            desc::FieldType::F32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "ColorG",
            "Color G",
            desc::FieldType::F32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "ColorB",
            "Color B",
            desc::FieldType::F32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "ColorA",
            "Color A",
            desc::FieldType::F32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "SortLayer",
            "Sort Layer",
            desc::FieldType::U32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "OrderInLayer",
            "Order In Layer",
            desc::FieldType::I32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "Visible",
            "Visible",
            desc::FieldType::Bool,
        ));
        cd.fields.push(desc::field_descriptor!(
            "FlipX",
            "Flip X",
            desc::FieldType::Bool,
        ));
        cd.fields.push(desc::field_descriptor!(
            "FlipY",
            "Flip Y",
            desc::FieldType::Bool,
        ));
        cd.fields.push(desc::field_descriptor!(
            "UseAssetPivot",
            "Use Asset Pivot",
            desc::FieldType::Bool,
        ));
        cd
    };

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
    fn descriptor_round_trips() {
        let mut world = World::new();
        world.register_component::<SpriteRenderer2D>("SpriteRenderer2D");
        let mut registry = NodeComponentRegistry::new();
        register_sprite_renderer_descriptor(&mut registry);

        let sprite_id = AssetId::new();
        let e = world.spawn();
        let r = SpriteRenderer2D::new(Handle::<Sprite>::new(sprite_id))
            .with_color([0.25, 0.5, 0.75, 0.8])
            .with_flip(true, false)
            .with_sort_layer(2)
            .with_order(-3)
            .with_pivot(crate::renderer::PivotMode::Override(Vec2::new(0.1, 0.9)));
        world.add_component(e, r);

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
            .unwrap()
            .unwrap();

        let loaded = world.spawn();
        (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

        let r2 = world.get_component::<SpriteRenderer2D>(loaded).unwrap();
        assert_eq!(r2.sprite.id(), sprite_id);
        assert_eq!(r2.color, [0.25, 0.5, 0.75, 0.8]);
        assert!(r2.flip_x());
        assert!(!r2.flip_y());
        assert_eq!(r2.sort_layer, 2);
        assert_eq!(r2.order_in_layer, -3);
        assert!(!r2.flags.get(FLAG_USE_ASSET_PIVOT));
        assert!((r2.pivot.x - 0.1).abs() < 1e-5);
        assert!((r2.pivot.y - 0.9).abs() < 1e-5);
    }
}
