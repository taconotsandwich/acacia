//! `NodeComponentDescriptor` registration for [`SpriteMask`].

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, ComponentTypeId};
use acacia_loader::Handle;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use crate::serde_helpers::{bool_field, field_error, float_field, int_field, parse_asset_id_field};
use crate::sprite_asset::Sprite;
use crate::sprite_mask::SpriteMask;

const SCHEMA_NAME: &str = "SpriteMask";
const DESCRIPTOR_KEY: &str = "acacia.render2d.SpriteMask";

pub fn register_sprite_mask_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(SCHEMA_NAME).is_some() {
        return;
    }

    let type_id = ComponentTypeId::of::<SpriteMask>();

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(mask) = world.get_component::<SpriteMask>(entity) else {
            return Ok(None);
        };
        let mut t = acacia_binary::Table::new();
        t.insert(
            "Sprite".into(),
            acacia_binary::Value::String(mask.sprite.id().to_string()),
        );
        t.insert(
            "AlphaCutoff".into(),
            acacia_binary::Value::Float(mask.alpha_cutoff as f64),
        );
        t.insert(
            "IsCustomRangeActive".into(),
            acacia_binary::Value::Boolean(mask.is_custom_range_active),
        );
        t.insert(
            "FrontSortLayer".into(),
            acacia_binary::Value::Integer(mask.front_sort_layer.index() as i64),
        );
        t.insert(
            "FrontSortOrder".into(),
            acacia_binary::Value::Integer(mask.front_sort_order.value() as i64),
        );
        t.insert(
            "BackSortLayer".into(),
            acacia_binary::Value::Integer(mask.back_sort_layer.index() as i64),
        );
        t.insert(
            "BackSortOrder".into(),
            acacia_binary::Value::Integer(mask.back_sort_order.value() as i64),
        );
        Ok(Some(acacia_binary::Value::Table(t)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let t = value.as_table().ok_or_else(|| NodeError::ComponentDeserialize {
            component: SCHEMA_NAME.to_string(),
            message: "expected value table".to_string(),
        })?;
        let sprite_id = parse_asset_id_field(SCHEMA_NAME, t, "Sprite", AssetId::NIL)?;
        let alpha_cutoff = float_field(SCHEMA_NAME, t, "AlphaCutoff", 0.5)?;
        if !alpha_cutoff.is_finite() || !(0.0..=1.0).contains(&alpha_cutoff) {
            return Err(field_error(
                SCHEMA_NAME,
                "AlphaCutoff",
                "must be finite and within 0.0..=1.0",
            ));
        }
        let is_custom_range_active = bool_field(SCHEMA_NAME, t, "IsCustomRangeActive", false)?;
        let front_sort_layer = SortLayer::new(int_field(SCHEMA_NAME, t, "FrontSortLayer", 0, 0, u8::MAX as i64)? as u8);
        let front_sort_order =
            SortOrder::new(int_field(SCHEMA_NAME, t, "FrontSortOrder", 0, i16::MIN as i64, i16::MAX as i64)? as i16);
        let back_sort_layer = SortLayer::new(int_field(SCHEMA_NAME, t, "BackSortLayer", 0, 0, u8::MAX as i64)? as u8);
        let back_sort_order =
            SortOrder::new(int_field(SCHEMA_NAME, t, "BackSortOrder", 0, i16::MIN as i64, i16::MAX as i64)? as i16);

        let sprite = if sprite_id != AssetId::NIL {
            match world.get_resource::<acacia_loader::AssetServer>() {
                Some(server) => server.load::<Sprite>(sprite_id),
                _ => Handle::<Sprite>::new(sprite_id),
            }
        } else {
            Handle::<Sprite>::new(sprite_id)
        };

        world.add_component(
            entity,
            SpriteMask {
                sprite,
                alpha_cutoff,
                is_custom_range_active,
                front_sort_layer,
                front_sort_order,
                back_sort_layer,
                back_sort_order,
            },
        );
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut t = acacia_binary::Table::new();
        t.insert("Sprite".into(), acacia_binary::Value::String(AssetId::NIL.to_string()));
        t.insert("AlphaCutoff".into(), acacia_binary::Value::Float(0.5));
        t.insert("IsCustomRangeActive".into(), acacia_binary::Value::Boolean(false));
        t.insert("FrontSortLayer".into(), acacia_binary::Value::Integer(0));
        t.insert("FrontSortOrder".into(), acacia_binary::Value::Integer(0));
        t.insert("BackSortLayer".into(), acacia_binary::Value::Integer(0));
        t.insert("BackSortOrder".into(), acacia_binary::Value::Integer(0));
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
        cd.fields.push(desc::field_descriptor!(
            "AlphaCutoff",
            "Alpha Cutoff",
            desc::FieldType::F32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "IsCustomRangeActive",
            "Custom Range Active",
            desc::FieldType::Bool,
        ));
        cd.fields.push(desc::field_descriptor!(
            "FrontSortLayer",
            "Front Sort Layer",
            desc::FieldType::U32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "FrontSortOrder",
            "Front Sort Order",
            desc::FieldType::I32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "BackSortLayer",
            "Back Sort Layer",
            desc::FieldType::U32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "BackSortOrder",
            "Back Sort Order",
            desc::FieldType::I32,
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
#[path = "tests/sprite_mask_serde/mod.rs"]
mod tests;
