use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;
use acacia_physics_core::node_descriptors::{
    character_controller_fields, collider_props_fields, common_rigidbody_fields, custom_ref, field,
    physics_component_descriptor,
};

use crate::components::{CharacterController3D, Collider3D, ColliderProps3D, Rigidbody3D};

pub fn register_collider_descriptor_3d(registry: &mut NodeComponentRegistry) {
    registry.register_with_component_descriptor::<Collider3D>(
        "Collider3D",
        physics_component_descriptor(
            "acacia.physics3d",
            desc::ComponentDimension::Requires3D,
            "Collider3D",
            "Collider3D",
            desc::EditorIcons::SHIELD_CHECK,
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
        ),
    );
}

pub fn register_collider_props_descriptor_3d(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<ColliderProps3D>(
        "ColliderProps3D",
        physics_component_descriptor(
            "acacia.physics3d",
            desc::ComponentDimension::Requires3D,
            "ColliderProps3D",
            "Collider Properties",
            desc::EditorIcons::ADJUSTMENTS_HORIZONTAL,
            collider_props_fields(desc::FieldType::Vec3),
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

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;
