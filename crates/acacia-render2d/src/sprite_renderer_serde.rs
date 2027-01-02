//! `NodeComponentDescriptor` registration for `SpriteRenderer`.
//!
//! value representation: individual scalar fields per the project convention.
//! Flag bits are serialized as four `Bool` fields (`Visible`, `FlipX`,
//! `FlipY`, `UseAssetPivot`) so editor TOML is human-readable.

use acacia_core::engine::ToScript;
use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Color, ComponentTypeId, FilterMode};
use acacia_loader::Handle;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};
use acacia_render::material::MaterialInstance;
use glam::Vec2;

use crate::renderer::{
    FLAG_FLIP_X, FLAG_FLIP_Y, FLAG_USE_ASSET_PIVOT, FLAG_VISIBLE, SpriteDrawMode, SpriteRenderer, SpriteRendererFlags,
};
use crate::serde_helpers::{bool_field, field_error, float_field, int_field, parse_asset_id_field};
use crate::sprite_asset::Sprite;
use crate::sprite_mask::SpriteMaskInteraction;

const SCHEMA_NAME: &str = "SpriteRenderer";
const DESCRIPTOR_KEY: &str = "acacia.render2d.SpriteRenderer";

/// The `FilterMode` value of a renderer that uses its atlas's filter.
const ATLAS_FILTER: &str = "Atlas";

#[cfg(any(feature = "authoring", test))]
fn filter_name(mode: Option<FilterMode>) -> &'static str {
    match mode {
        Some(FilterMode::Nearest) => "Nearest",
        Some(FilterMode::Linear) => "Linear",
        _ => ATLAS_FILTER,
    }
}

fn filter_from_name(name: &str) -> Option<Option<FilterMode>> {
    match name {
        ATLAS_FILTER => Some(None),
        "Nearest" => Some(Some(FilterMode::Nearest)),
        "Linear" => Some(Some(FilterMode::Linear)),
        _ => None,
    }
}

pub fn register_sprite_renderer_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(SCHEMA_NAME).is_some() {
        return;
    }

    let type_id = ComponentTypeId::of::<SpriteRenderer>();

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(r) = world.get_component::<SpriteRenderer>(entity) else {
            return Ok(None);
        };
        let mut t = acacia_binary::Table::new();
        t.insert("Sprite".into(), acacia_binary::Value::String(r.sprite.id().to_string()));
        t.insert("PivotX".into(), acacia_binary::f32_to_value(r.pivot.x));
        t.insert("PivotY".into(), acacia_binary::f32_to_value(r.pivot.y));
        t.insert("ColorR".into(), acacia_binary::f32_to_value(r.color.r()));
        t.insert("ColorG".into(), acacia_binary::f32_to_value(r.color.g()));
        t.insert("ColorB".into(), acacia_binary::f32_to_value(r.color.b()));
        t.insert("ColorA".into(), acacia_binary::f32_to_value(r.color.a()));
        t.insert("FillR".into(), acacia_binary::f32_to_value(r.fill.r()));
        t.insert("FillG".into(), acacia_binary::f32_to_value(r.fill.g()));
        t.insert("FillB".into(), acacia_binary::f32_to_value(r.fill.b()));
        t.insert("FillA".into(), acacia_binary::f32_to_value(r.fill.a()));
        t.insert(
            "SortLayer".into(),
            acacia_binary::Value::Integer(r.sort_layer.index() as i64),
        );
        t.insert(
            "SortOrder".into(),
            acacia_binary::Value::Integer(r.sort_order.value() as i64),
        );
        t.insert("Visible".into(), acacia_binary::Value::Boolean(r.is_visible()));
        t.insert("FlipX".into(), acacia_binary::Value::Boolean(r.flip_x()));
        t.insert("FlipY".into(), acacia_binary::Value::Boolean(r.flip_y()));
        t.insert(
            "UseAssetPivot".into(),
            acacia_binary::Value::Boolean(r.flags.get(FLAG_USE_ASSET_PIVOT)),
        );
        t.insert(
            "DrawMode".into(),
            acacia_binary::Value::String(r.draw_mode.as_str().to_string()),
        );
        t.insert("SizeX".into(), acacia_binary::f32_to_value(r.size.x));
        t.insert("SizeY".into(), acacia_binary::f32_to_value(r.size.y));
        t.insert(
            "FilterMode".into(),
            acacia_binary::Value::String(filter_name(r.filter_mode).to_string()),
        );
        t.insert(
            "MaskInteraction".into(),
            acacia_binary::Value::String(r.mask_interaction.as_str().to_string()),
        );
        t.insert(
            "Material".into(),
            acacia_binary::Value::String(r.material.as_ref().map_or(AssetId::NIL, Handle::id).to_string()),
        );
        Ok(Some(acacia_binary::Value::Table(t)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let t = value.as_table().ok_or_else(|| NodeError::ComponentDeserialize {
            component: SCHEMA_NAME.to_string(),
            message: "expected value table".to_string(),
        })?;

        let sprite_id = parse_asset_id_field(SCHEMA_NAME, t, "Sprite", AssetId::NIL)?;
        let pivot = Vec2::new(
            float_field(SCHEMA_NAME, t, "PivotX", 0.5)?,
            float_field(SCHEMA_NAME, t, "PivotY", 0.5)?,
        );
        let color = Color::try_new(
            float_field(SCHEMA_NAME, t, "ColorR", 1.0)?,
            float_field(SCHEMA_NAME, t, "ColorG", 1.0)?,
            float_field(SCHEMA_NAME, t, "ColorB", 1.0)?,
            float_field(SCHEMA_NAME, t, "ColorA", 1.0)?,
        )
        .ok_or_else(|| field_error(SCHEMA_NAME, "Color", "must have channels in 0..=1"))?;
        let fill = Color::try_new(
            float_field(SCHEMA_NAME, t, "FillR", 0.0)?,
            float_field(SCHEMA_NAME, t, "FillG", 0.0)?,
            float_field(SCHEMA_NAME, t, "FillB", 0.0)?,
            float_field(SCHEMA_NAME, t, "FillA", 0.0)?,
        )
        .ok_or_else(|| field_error(SCHEMA_NAME, "Fill", "must have channels in 0..=1"))?;
        let sort_layer = SortLayer::new(int_field(SCHEMA_NAME, t, "SortLayer", 0, 0, u8::MAX as i64)? as u8);
        let sort_order =
            SortOrder::new(int_field(SCHEMA_NAME, t, "SortOrder", 0, i16::MIN as i64, i16::MAX as i64)? as i16);

        let visible = bool_field(SCHEMA_NAME, t, "Visible", true)?;
        let flip_x = bool_field(SCHEMA_NAME, t, "FlipX", false)?;
        let flip_y = bool_field(SCHEMA_NAME, t, "FlipY", false)?;
        let use_asset_pivot = bool_field(SCHEMA_NAME, t, "UseAssetPivot", true)?;
        let draw_mode = match t.get("DrawMode") {
            None => SpriteDrawMode::Simple,
            Some(value) => {
                let text = value
                    .as_str()
                    .ok_or_else(|| field_error(SCHEMA_NAME, "DrawMode", "must be a string"))?;
                SpriteDrawMode::from_name(text)
                    .ok_or_else(|| field_error(SCHEMA_NAME, "DrawMode", format!("has invalid value '{text}'")))?
            }
        };
        let size = Vec2::new(
            float_field(SCHEMA_NAME, t, "SizeX", 1.0)?,
            float_field(SCHEMA_NAME, t, "SizeY", 1.0)?,
        );
        if !size.is_finite() || size.x < 0.0 || size.y < 0.0 {
            return Err(NodeError::ComponentDeserialize {
                component: SCHEMA_NAME.to_string(),
                message: "fields 'SizeX' and 'SizeY' must be finite and non-negative".to_string(),
            });
        }
        let filter_mode = match t.get("FilterMode") {
            None => None,
            Some(value) => {
                let text = value
                    .as_str()
                    .ok_or_else(|| field_error(SCHEMA_NAME, "FilterMode", "must be a string"))?;
                filter_from_name(text)
                    .ok_or_else(|| field_error(SCHEMA_NAME, "FilterMode", format!("has invalid value '{text}'")))?
            }
        };
        let mask_interaction = match t.get("MaskInteraction") {
            None => SpriteMaskInteraction::None,
            Some(value) => {
                let text = value
                    .as_str()
                    .ok_or_else(|| field_error(SCHEMA_NAME, "MaskInteraction", "must be a string"))?;
                SpriteMaskInteraction::from_name(text)
                    .ok_or_else(|| field_error(SCHEMA_NAME, "MaskInteraction", format!("has invalid value '{text}'")))?
            }
        };
        let material_id = parse_asset_id_field(SCHEMA_NAME, t, "Material", AssetId::NIL)?;

        let mut flags = SpriteRendererFlags(0);
        flags.set(FLAG_VISIBLE, visible);
        flags.set(FLAG_FLIP_X, flip_x);
        flags.set(FLAG_FLIP_Y, flip_y);
        flags.set(FLAG_USE_ASSET_PIVOT, use_asset_pivot);

        // Resolve the sprite handle through the `AssetServer` when present so
        // the asset (and its transitive dependencies — `TextureAtlas` and
        // `Texture`) start loading. Falling back to a raw `Handle::new` when no
        // server is wired preserves the existing test fixtures that
        // hand-populate handles via `set_loaded`.
        let sprite = if sprite_id != AssetId::NIL {
            match world.get_resource::<acacia_loader::AssetServer>() {
                Some(server) => server.load::<Sprite>(sprite_id),
                _ => Handle::<Sprite>::new(sprite_id),
            }
        } else {
            Handle::<Sprite>::new(sprite_id)
        };

        let material = if material_id != AssetId::NIL {
            Some(match world.get_resource::<acacia_loader::AssetServer>() {
                Some(server) => server.load::<MaterialInstance>(material_id),
                _ => Handle::<MaterialInstance>::new(material_id),
            })
        } else {
            None
        };

        let renderer = SpriteRenderer {
            sprite,
            pivot: pivot.to_script(),
            color,
            fill,
            sort_layer,
            sort_order,
            flags,
            draw_mode,
            size: size.to_script(),
            filter_mode,
            mask_interaction,
            material,
        };
        world.add_component(entity, renderer);
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut t = acacia_binary::Table::new();
        t.insert("Sprite".into(), acacia_binary::Value::String(AssetId::NIL.to_string()));
        t.insert("PivotX".into(), acacia_binary::Value::Float(0.5));
        t.insert("PivotY".into(), acacia_binary::Value::Float(0.5));
        t.insert("ColorR".into(), acacia_binary::Value::Float(1.0));
        t.insert("ColorG".into(), acacia_binary::Value::Float(1.0));
        t.insert("ColorB".into(), acacia_binary::Value::Float(1.0));
        t.insert("ColorA".into(), acacia_binary::Value::Float(1.0));
        t.insert("FillR".into(), acacia_binary::Value::Float(0.0));
        t.insert("FillG".into(), acacia_binary::Value::Float(0.0));
        t.insert("FillB".into(), acacia_binary::Value::Float(0.0));
        t.insert("FillA".into(), acacia_binary::Value::Float(0.0));
        t.insert("SortLayer".into(), acacia_binary::Value::Integer(0));
        t.insert("SortOrder".into(), acacia_binary::Value::Integer(0));
        t.insert("Visible".into(), acacia_binary::Value::Boolean(true));
        t.insert("FlipX".into(), acacia_binary::Value::Boolean(false));
        t.insert("FlipY".into(), acacia_binary::Value::Boolean(false));
        t.insert("UseAssetPivot".into(), acacia_binary::Value::Boolean(true));
        t.insert(
            "DrawMode".into(),
            acacia_binary::Value::String(SpriteDrawMode::Simple.as_str().to_string()),
        );
        t.insert("SizeX".into(), acacia_binary::Value::Float(1.0));
        t.insert("SizeY".into(), acacia_binary::Value::Float(1.0));
        t.insert(
            "FilterMode".into(),
            acacia_binary::Value::String(ATLAS_FILTER.to_string()),
        );
        t.insert(
            "MaskInteraction".into(),
            acacia_binary::Value::String(SpriteMaskInteraction::None.as_str().to_string()),
        );
        t.insert(
            "Material".into(),
            acacia_binary::Value::String(AssetId::NIL.to_string()),
        );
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
        )
        .with_icon(desc::EditorIcons::PHOTO);
        cd.fields.push(desc::field_descriptor!(
            "Sprite",
            "Sprite",
            desc::FieldType::AssetRef { asset_type: None },
        ));
        cd.fields
            .push(desc::field_descriptor!("PivotX", "Pivot X", desc::FieldType::F32,));
        cd.fields
            .push(desc::field_descriptor!("PivotY", "Pivot Y", desc::FieldType::F32,));
        cd.fields
            .push(desc::field_descriptor!("ColorR", "Color R", desc::FieldType::F32,));
        cd.fields
            .push(desc::field_descriptor!("ColorG", "Color G", desc::FieldType::F32,));
        cd.fields
            .push(desc::field_descriptor!("ColorB", "Color B", desc::FieldType::F32,));
        cd.fields
            .push(desc::field_descriptor!("ColorA", "Color A", desc::FieldType::F32,));
        cd.fields
            .push(desc::field_descriptor!("FillR", "Fill R", desc::FieldType::F32,));
        cd.fields
            .push(desc::field_descriptor!("FillG", "Fill G", desc::FieldType::F32,));
        cd.fields
            .push(desc::field_descriptor!("FillB", "Fill B", desc::FieldType::F32,));
        cd.fields
            .push(desc::field_descriptor!("FillA", "Fill A", desc::FieldType::F32,));
        cd.fields
            .push(desc::field_descriptor!("SortLayer", "Sort Layer", desc::FieldType::U8,));
        cd.fields
            .push(desc::field_descriptor!("SortOrder", "Sort Order", desc::FieldType::I16,));
        cd.fields
            .push(desc::field_descriptor!("Visible", "Visible", desc::FieldType::Bool,));
        cd.fields
            .push(desc::field_descriptor!("FlipX", "Flip X", desc::FieldType::Bool,));
        cd.fields
            .push(desc::field_descriptor!("FlipY", "Flip Y", desc::FieldType::Bool,));
        cd.fields.push(desc::field_descriptor!(
            "UseAssetPivot",
            "Use Asset Pivot",
            desc::FieldType::Bool,
        ));
        cd.fields.push(desc::field_descriptor!(
            "DrawMode",
            "Draw Mode",
            desc::enum_field_type!(vec!["Simple".to_string(), "Sliced".to_string(), "Tiled".to_string(),]),
        ));
        cd.fields
            .push(desc::field_descriptor!("SizeX", "Size X", desc::FieldType::F32,));
        cd.fields
            .push(desc::field_descriptor!("SizeY", "Size Y", desc::FieldType::F32,));
        cd.fields.push(desc::field_descriptor!(
            "FilterMode",
            "Filter Mode",
            desc::enum_field_type!(vec![
                ATLAS_FILTER.to_string(),
                "Nearest".to_string(),
                "Linear".to_string(),
            ]),
        ));
        cd.fields.push(desc::field_descriptor!(
            "MaskInteraction",
            "Mask Interaction",
            desc::enum_field_type!(vec![
                "None".to_string(),
                "VisibleInsideMask".to_string(),
                "VisibleOutsideMask".to_string(),
            ]),
        ));
        cd.fields.push(desc::field_descriptor!(
            "Material",
            "Material",
            desc::FieldType::AssetRef { asset_type: None },
        ));
        cd
    };

    let descriptor =
        NodeComponentDescriptor::with_component_descriptor(SCHEMA_NAME, cd, type_id, deserialize_fn, Vec::new());
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(serialize_fn, default_fn);
    registry.register_custom(descriptor);
}

#[cfg(test)]
#[path = "tests/sprite_renderer_serde/mod.rs"]
mod tests;
