//! TOML node-descriptor registration for `Rigidbody2D`, `Collider2D`,
//! `ColliderProps2D`, and `CharacterController2D`.

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::ComponentTypeId;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};
use acacia_physics_core::node_descriptors::{
    character_controller_fields, collider_props_fields, common_rigidbody_fields, field, physics_component_descriptor,
};

use crate::components::{CharacterController2D, Collider2D, ColliderProps2D, Rigidbody2D};

pub fn register_rigidbody_descriptor_2d(registry: &mut NodeComponentRegistry) {
    let mut fields = common_rigidbody_fields(
        vec!["dynamic".to_string(), "kinematic".to_string(), "static".to_string()],
        desc::FieldType::Bool,
        "acacia.physics2d.BVec2",
    );
    fields.push(field("world", "World", desc::FieldType::U32));
    fields.push(field(
        "interpolation",
        "Interpolation",
        desc::enum_field_type!(vec!["none".to_string(), "interpolate".to_string()]),
    ));
    registry.register_with_default_component_descriptor::<Rigidbody2D>(
        "Rigidbody2D",
        physics_component_descriptor(
            "acacia.physics2d",
            desc::ComponentDimension::Requires2D,
            "Rigidbody2D",
            "Rigidbody 2D",
            desc::EditorIcons::CIRCLE_STACK,
            fields,
        ),
    );
}

pub fn register_collider_props_descriptor_2d(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<ColliderProps2D>(
        "ColliderProps2D",
        physics_component_descriptor(
            "acacia.physics2d",
            desc::ComponentDimension::Requires2D,
            "ColliderProps2D",
            "Collider Props 2D",
            desc::EditorIcons::ADJUSTMENTS_HORIZONTAL,
            collider_props_fields(desc::FieldType::Vec2),
        ),
    );
}

pub fn register_character_controller_descriptor_2d(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<CharacterController2D>(
        "CharacterController2D",
        physics_component_descriptor(
            "acacia.physics2d",
            desc::ComponentDimension::Requires2D,
            "CharacterController2D",
            "Character Controller 2D",
            desc::EditorIcons::IDENTIFICATION,
            character_controller_fields("acacia.physics2d.CharacterShape2D"),
        ),
    );
}

pub fn register_collider_descriptor_2d(registry: &mut NodeComponentRegistry) {
    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        world
            .get_component::<Collider2D>(entity)
            .map(|collider| acacia_binary::to_value(&*collider))
            .transpose()
            .map_err(|error| acacia_node::NodeError::ComponentSerialize {
                component: "Collider2D".to_string(),
                message: error.to_string(),
            })
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let shape = value.get("shape").and_then(|v| v.as_str()).unwrap_or("");
        match shape {
            "circle" | "box" | "capsule" | "polygon" | "edge" => {
                let component: Collider2D =
                    acacia_binary::from_value(value.clone()).map_err(|e| NodeError::ComponentDeserialize {
                        component: "Collider2D".to_string(),
                        message: e.to_string(),
                    })?;
                world.add_component(entity, component);
                Ok(())
            }
            other => Err(NodeError::ComponentDeserialize {
                component: "Collider2D".to_string(),
                message: format!("unknown shape '{other}' (expected circle, box, capsule, polygon, or edge)"),
            }),
        }
    });

    let component_descriptor = physics_component_descriptor(
        "acacia.physics2d",
        desc::ComponentDimension::Requires2D,
        "Collider2D",
        "Collider 2D",
        desc::EditorIcons::SHIELD_CHECK,
        vec![
            field(
                "shape",
                "Shape",
                desc::enum_field_type!(vec![
                    "circle".to_string(),
                    "box".to_string(),
                    "capsule".to_string(),
                    "polygon".to_string(),
                    "edge".to_string(),
                ]),
            ),
            field("radius", "Radius", desc::FieldType::F32),
            field("half_extents", "Half Extents", desc::FieldType::Vec2),
            field("half_height", "Half Height", desc::FieldType::F32),
            field(
                "vertices",
                "Vertices",
                desc::FieldType::Array {
                    element: Box::new(desc::FieldType::Vec2),
                },
            ),
            field(
                "points",
                "Points",
                desc::FieldType::Array {
                    element: Box::new(desc::FieldType::Vec2),
                },
            ),
        ],
    );

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        "Collider2D",
        component_descriptor,
        ComponentTypeId::of::<Collider2D>(),
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(serialize_fn, None);
    registry.register_custom(descriptor);
}

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;
