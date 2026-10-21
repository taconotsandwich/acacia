use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;

use crate::components::{CharacterController3D, Collider3D, ColliderProps3D, Rigidbody3D};

pub fn register_collider_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_component_descriptor::<Collider3D>(
        "Collider3D",
        physics_descriptor(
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
                        "TriMesh".to_string(),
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

pub fn register_collider_props_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<ColliderProps3D>(
        "ColliderProps3D",
        physics_descriptor(
            "ColliderProps3D",
            "Collider Properties",
            desc::EditorIcons::ADJUSTMENTS_HORIZONTAL,
            vec![
                field("offset", "Offset", desc::FieldType::Vec3),
                field("is_trigger", "Is Trigger", desc::FieldType::Bool),
                field(
                    "material",
                    "Material",
                    desc::FieldType::Table {
                        fields: vec![
                            field("friction", "Friction", desc::FieldType::F32),
                            field("restitution", "Restitution", desc::FieldType::F32),
                            combine_mode_field("friction_combine", "Friction Combine"),
                            combine_mode_field("restitution_combine", "Restitution Combine"),
                        ],
                    },
                ),
                field("density", "Density", desc::FieldType::F32),
                field("contact_skin", "Contact Skin", desc::FieldType::F32),
                field(
                    "filter",
                    "Collision Filter",
                    desc::FieldType::Table {
                        fields: vec![
                            layer_mask_field("membership", "Membership"),
                            layer_mask_field("mask", "Mask"),
                        ],
                    },
                ),
            ],
        ),
    );
}

pub fn register_rigidbody_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<Rigidbody3D>(
        "Rigidbody3D",
        physics_descriptor(
            "Rigidbody3D",
            "Rigidbody3D",
            desc::EditorIcons::CIRCLE_STACK,
            vec![
                field(
                    "body_type",
                    "Body Type",
                    desc::enum_field_type!(vec![
                        "Dynamic".to_string(),
                        "Kinematic".to_string(),
                        "Static".to_string(),
                    ]),
                ),
                field("gravity_scale", "Gravity Scale", desc::FieldType::F32),
                field("linear_damping", "Linear Damping", desc::FieldType::F32),
                field("angular_damping", "Angular Damping", desc::FieldType::F32),
                field(
                    "freeze_rotation",
                    "Freeze Rotation",
                    custom_ref("acacia.physics3d.BVec3"),
                ),
                field(
                    "freeze_position",
                    "Freeze Position",
                    custom_ref("acacia.physics3d.BVec3"),
                ),
                field("ccd_enabled", "CCD Enabled", desc::FieldType::Bool),
                field("mass_override", "Mass Override", desc::FieldType::F32),
            ],
        ),
    );
}

pub fn register_character_controller_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<CharacterController3D>(
        "CharacterController3D",
        physics_descriptor(
            "CharacterController3D",
            "Character Controller",
            desc::EditorIcons::IDENTIFICATION,
            vec![
                field(
                    "shape",
                    "Shape",
                    custom_ref("acacia.physics3d.CharacterShape"),
                ),
                field("skin_width", "Skin Width", desc::FieldType::F32),
                field("slope_limit", "Slope Limit", desc::FieldType::F32),
                field("step_height", "Step Height", desc::FieldType::F32),
                field("snap_to_ground", "Snap To Ground", desc::FieldType::F32),
                layer_mask_field("layers", "Layers"),
                field("max_iterations", "Max Iterations", desc::FieldType::U32),
            ],
        ),
    );
}

fn physics_descriptor(
    name: &'static str,
    _display_name: &'static str,
    icon: &'static str,
    fields: Vec<desc::FieldDescriptor>,
) -> desc::ComponentDescriptor {
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new(format!("acacia.physics3d.{name}")).unwrap(),
        name,
        if name.ends_with("2D") || name.ends_with("3D") {
            name
        } else {
            _display_name
        },
        desc::ComponentCategory::Physics,
        desc::ComponentClassification::authoring(),
        // The 3D physics family (colliders, rigidbody, character controller)
        // simulates in 3D world space.
        desc::ComponentDimension::Requires3D,
    )
    .with_icon(icon);
    descriptor.fields = fields;
    descriptor
}

fn field(
    name: &'static str,
    _display_name: &'static str,
    ty: desc::FieldType,
) -> desc::FieldDescriptor {
    desc::field_descriptor!(name, _display_name, ty)
}

/// A `u32` collision-layer mask. The `Flags` attribute marks the field as a
/// 32-bit bitmask so the inspector renders the layer-mask checklist (decoding
/// authored layer names) instead of a raw integer field. The same attribute
/// name backs the C# `[Flags]` script-field mapping, so both share one widget.
fn layer_mask_field(name: &'static str, display_name: &'static str) -> desc::FieldDescriptor {
    let descriptor = field(name, display_name, desc::FieldType::U32);
    #[cfg(feature = "authoring")]
    let descriptor = {
        let mut descriptor = descriptor;
        descriptor
            .attributes
            .push(desc::FieldAttribute::marker("PhysicsLayers"));
        descriptor.default_value = Some(desc::DescriptorValue(
            (if name == "membership" { 1u32 } else { u32::MAX }).into(),
        ));
        descriptor
    };
    descriptor
}

fn combine_mode_field(name: &'static str, display_name: &'static str) -> desc::FieldDescriptor {
    field(
        name,
        display_name,
        desc::enum_field_type!(vec![
            "Average".to_string(),
            "Minimum".to_string(),
            "Maximum".to_string(),
            "Multiply".to_string(),
        ]),
    )
}

fn custom_ref(key: &'static str) -> desc::FieldType {
    desc::FieldType::Custom {
        descriptor: desc::DescriptorRef::new(desc::DescriptorKey::new(key).unwrap()),
    }
}

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;
