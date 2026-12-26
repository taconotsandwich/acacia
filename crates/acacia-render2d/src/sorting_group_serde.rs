//! `NodeComponentDescriptor` registration for [`SortingGroup`].

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::ComponentTypeId;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use crate::serde_helpers::int_field;
use crate::sorting_group::SortingGroup;

const SCHEMA_NAME: &str = "SortingGroup";
const DESCRIPTOR_KEY: &str = "acacia.render2d.SortingGroup";

pub fn register_sorting_group_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(SCHEMA_NAME).is_some() {
        return;
    }

    let type_id = ComponentTypeId::of::<SortingGroup>();

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(group) = world.get_component::<SortingGroup>(entity) else {
            return Ok(None);
        };
        let mut t = acacia_binary::Table::new();
        t.insert(
            "SortLayer".into(),
            acacia_binary::Value::Integer(group.sort_layer.index() as i64),
        );
        t.insert(
            "SortOrder".into(),
            acacia_binary::Value::Integer(group.sort_order.value() as i64),
        );
        Ok(Some(acacia_binary::Value::Table(t)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let t = value.as_table().ok_or_else(|| NodeError::ComponentDeserialize {
            component: SCHEMA_NAME.to_string(),
            message: "expected value table".to_string(),
        })?;
        let sort_layer = SortLayer::new(int_field(SCHEMA_NAME, t, "SortLayer", 0, 0, u8::MAX as i64)? as u8);
        let sort_order =
            SortOrder::new(int_field(SCHEMA_NAME, t, "SortOrder", 0, i16::MIN as i64, i16::MAX as i64)? as i16);
        world.add_component(entity, SortingGroup { sort_layer, sort_order });
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut t = acacia_binary::Table::new();
        t.insert("SortLayer".into(), acacia_binary::Value::Integer(0));
        t.insert("SortOrder".into(), acacia_binary::Value::Integer(0));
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
        .with_icon(desc::EditorIcons::SQUARE_2_STACK);
        cd.fields
            .push(desc::field_descriptor!("SortLayer", "Sort Layer", desc::FieldType::U32,));
        cd.fields
            .push(desc::field_descriptor!("SortOrder", "Sort Order", desc::FieldType::I32,));
        cd
    };

    let descriptor =
        NodeComponentDescriptor::with_component_descriptor(SCHEMA_NAME, cd, type_id, deserialize_fn, Vec::new());
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(serialize_fn, default_fn);
    registry.register_custom(descriptor);
}

#[cfg(test)]
#[path = "tests/sorting_group_serde/mod.rs"]
mod tests;
