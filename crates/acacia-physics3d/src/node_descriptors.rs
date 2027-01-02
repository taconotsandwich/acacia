use acacia_api_desc as desc;
use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_node::node_component::with_optional_entity_ref;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry};
use acacia_physics_core::joint_serde::DEFAULT_DISTANCE;
use acacia_physics_core::node_descriptors::{
    character_controller_fields, collider_fields, common_rigidbody_fields, custom_ref, field, field_with_default,
    joint_fields, joint_limits_field, joint_motor_field, joint_spring_fields, physics_component_descriptor,
};

use crate::components::joint::DEFAULT_JOINT_AXIS;
use crate::components::{CharacterController3D, Collider3D, Joint3D, Rigidbody3D};

pub fn register_collider_descriptor_3d(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<Collider3D>(
        "Collider3D",
        physics_component_descriptor(
            "acacia.physics3d",
            desc::ComponentDimension::Requires3D,
            "Collider3D",
            "Collider3D",
            desc::EditorIcons::SHIELD_CHECK,
            collider_fields(
                vec![
                    field(
                        "type",
                        "Type",
                        desc::enum_field_type!(vec![
                            "Sphere".to_string(),
                            "Box".to_string(),
                            "Capsule".to_string(),
                            "Cylinder".to_string(),
                            "Cone".to_string(),
                            "ConvexHull".to_string(),
                            "Mesh".to_string(),
                            "Heightfield".to_string(),
                        ]),
                    ),
                    field("radius", "Radius", desc::FieldType::F32),
                    field("half_height", "Half Height", desc::FieldType::F32),
                    field("half_extents", "Half Extents", desc::FieldType::Vec3),
                    field(
                        "points",
                        "Points",
                        desc::FieldType::Array {
                            element: Box::new(desc::FieldType::Vec3),
                        },
                    ),
                    field(
                        "vertices",
                        "Vertices",
                        desc::FieldType::Array {
                            element: Box::new(desc::FieldType::Vec3),
                        },
                    ),
                    field(
                        "indices",
                        "Indices",
                        desc::FieldType::Array {
                            element: Box::new(desc::FieldType::Array {
                                element: Box::new(desc::FieldType::U32),
                            }),
                        },
                    ),
                    field(
                        "heights",
                        "Heights",
                        desc::FieldType::Array {
                            element: Box::new(desc::FieldType::Array {
                                element: Box::new(desc::FieldType::F32),
                            }),
                        },
                    ),
                    field("scale", "Scale", desc::FieldType::Vec3),
                ],
                desc::FieldType::Vec3,
            ),
        ),
    );
}

pub fn register_rigidbody_descriptor_3d(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<Rigidbody3D>(
        "Rigidbody3D",
        physics_component_descriptor(
            "acacia.physics3d",
            desc::ComponentDimension::Requires3D,
            "Rigidbody3D",
            "Rigidbody3D",
            desc::EditorIcons::CIRCLE_STACK,
            common_rigidbody_fields(
                vec!["Dynamic".to_string(), "Kinematic".to_string(), "Static".to_string()],
                custom_ref("acacia.physics3d.BVec3"),
                "acacia.physics3d.BVec3",
            ),
        ),
    );
}

pub fn register_character_controller_descriptor_3d(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<CharacterController3D>(
        "CharacterController3D",
        physics_component_descriptor(
            "acacia.physics3d",
            desc::ComponentDimension::Requires3D,
            "CharacterController3D",
            "Character Controller",
            desc::EditorIcons::IDENTIFICATION,
            character_controller_fields("acacia.physics3d.CharacterShape"),
        ),
    );
}

/// Register `Joint3D`'s descriptor and codecs. Its bodies save as node ids and
/// load back as the entities those nodes are.
pub fn register_joint_descriptor_3d(registry: &mut NodeComponentRegistry) {
    let mut kind_fields = vec![
        field_with_default("axis", "Axis", desc::FieldType::Vec3, &DEFAULT_JOINT_AXIS.to_array()),
        joint_limits_field("limits", "Limits"),
        joint_motor_field(),
        field("swing_limit", "Swing Limit", desc::FieldType::F32),
        joint_limits_field("twist_limits", "Twist Limits"),
        field("min_distance", "Minimum Distance", desc::FieldType::F32),
        field_with_default(
            "max_distance",
            "Maximum Distance",
            desc::FieldType::F32,
            &[DEFAULT_DISTANCE],
        ),
    ];
    kind_fields.extend(joint_spring_fields());
    let registration = NodeComponentDescriptor::serde_with_default::<Joint3D>(
        "Joint3D",
        physics_component_descriptor(
            "acacia.physics3d",
            desc::ComponentDimension::Requires3D,
            "Joint3D",
            "Joint 3D",
            desc::EditorIcons::LINK,
            joint_fields(
                vec![
                    "Fixed".to_string(),
                    "Revolute".to_string(),
                    "Prismatic".to_string(),
                    "Spherical".to_string(),
                    "Rope".to_string(),
                    "Spring".to_string(),
                ],
                kind_fields,
                desc::FieldType::Vec3,
            ),
        ),
    );
    let registration = with_optional_entity_ref::<Joint3D>(
        registration,
        "body_a",
        |joint| Some(joint.body_a()),
        |joint, body| joint.set_body_a(body.unwrap_or(Entity::PLACEHOLDER)),
    );
    registry.register_custom(with_optional_entity_ref::<Joint3D>(
        registration,
        "body_b",
        |joint| Some(joint.body_b()),
        |joint, body| joint.set_body_b(body.unwrap_or(Entity::PLACEHOLDER)),
    ));
}

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;
