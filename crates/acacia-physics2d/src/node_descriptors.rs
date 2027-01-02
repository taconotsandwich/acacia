//! TOML node-descriptor registration for `Rigidbody2D`, `Collider2D`,
//! `CharacterController2D` and `Joint2D`.

use acacia_api_desc as desc;
use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_node::node_component::with_optional_entity_ref;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry};
use acacia_physics_core::joint_serde::DEFAULT_DISTANCE;
use acacia_physics_core::node_descriptors::{
    character_controller_fields, collider_fields, common_rigidbody_fields, field, field_with_default, joint_fields,
    joint_limits_field, joint_motor_field, joint_spring_fields, physics_component_descriptor,
};

use crate::components::joint::DEFAULT_JOINT_AXIS;
use crate::components::{CharacterController2D, Collider2D, Joint2D, Rigidbody2D};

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

/// Register `Joint2D`'s descriptor and codecs. Its bodies save as node ids and
/// load back as the entities those nodes are.
pub fn register_joint_descriptor_2d(registry: &mut NodeComponentRegistry) {
    let mut kind_fields = vec![
        field_with_default("axis", "Axis", desc::FieldType::Vec2, &DEFAULT_JOINT_AXIS.to_array()),
        joint_limits_field("limits", "Limits"),
        joint_motor_field(),
        field_with_default(
            "max_distance",
            "Maximum Distance",
            desc::FieldType::F32,
            &[DEFAULT_DISTANCE],
        ),
    ];
    kind_fields.extend(joint_spring_fields());
    let registration = NodeComponentDescriptor::serde_with_default::<Joint2D>(
        "Joint2D",
        physics_component_descriptor(
            "acacia.physics2d",
            desc::ComponentDimension::Requires2D,
            "Joint2D",
            "Joint 2D",
            desc::EditorIcons::LINK,
            joint_fields(
                vec![
                    "Fixed".to_string(),
                    "Revolute".to_string(),
                    "Prismatic".to_string(),
                    "Distance".to_string(),
                    "Spring".to_string(),
                ],
                kind_fields,
                desc::FieldType::Vec2,
            ),
        ),
    );
    let registration = with_optional_entity_ref::<Joint2D>(
        registration,
        "body_a",
        |joint| Some(joint.body_a()),
        |joint, body| joint.set_body_a(body.unwrap_or(Entity::PLACEHOLDER)),
    );
    registry.register_custom(with_optional_entity_ref::<Joint2D>(
        registration,
        "body_b",
        |joint| Some(joint.body_b()),
        |joint, body| joint.set_body_b(body.unwrap_or(Entity::PLACEHOLDER)),
    ));
}

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;
