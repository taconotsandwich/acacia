//! TOML node-descriptor registration for `Rigidbody2D`, `Collider2D` and
//! `CharacterController2D`.

use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;
use acacia_physics_core::node_descriptors::{
    character_controller_fields, collider_fields, common_rigidbody_fields, field, physics_component_descriptor,
};

use crate::components::{CharacterController2D, Collider2D, Rigidbody2D};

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
    registry.register_with_default_component_descriptor::<Collider2D>(
        "Collider2D",
        physics_component_descriptor(
            "acacia.physics2d",
            desc::ComponentDimension::Requires2D,
            "Collider2D",
            "Collider 2D",
            desc::EditorIcons::SHIELD_CHECK,
            collider_fields(
                vec![
                    field(
                        "type",
                        "Type",
                        desc::enum_field_type!(vec![
                            "Circle".to_string(),
                            "Box".to_string(),
                            "Capsule".to_string(),
                            "Polygon".to_string(),
                            "Edge".to_string(),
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
                desc::FieldType::Vec2,
            ),
        ),
    );
}

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;
