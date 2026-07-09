use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;

use crate::components::{CharacterController3D, Collider3D, ColliderProps3D, Rigidbody3D};

pub fn register_collider_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_component_descriptor::<Collider3D>(
        "Collider3D",
        physics_descriptor(
            "Collider3D",
            "Collider3D",
            vec![
                field(
                    "type",
                    "Type",
                    desc::FieldType::Enum {
                        variants: vec![
                            "Sphere".to_string(),
                            "Box".to_string(),
                            "Capsule".to_string(),
                            "Cylinder".to_string(),
                            "Cone".to_string(),
                            "ConvexHull".to_string(),
                            "TriMesh".to_string(),
                            "Heightfield".to_string(),
                        ],
                    },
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
        "ColliderProps",
        physics_descriptor(
            "ColliderProps",
            "Collider Properties",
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
            vec![
                field(
                    "body_type",
                    "Body Type",
                    desc::FieldType::Enum {
                        variants: vec![
                            "Dynamic".to_string(),
                            "Kinematic".to_string(),
                            "Static".to_string(),
                        ],
                    },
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
    display_name: &'static str,
    fields: Vec<desc::FieldDescriptor>,
) -> desc::ComponentDescriptor {
    let display_name = dimensioned_component_display_name(name, display_name);
    let mut descriptor = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new(format!("acacia.physics3d.{name}")).unwrap(),
        name,
        display_name,
        desc::ComponentCategory::Physics,
        desc::ComponentClassification::authoring(),
        // The 3D physics family (colliders, rigidbody, character controller)
        // simulates in 3D world space.
        desc::ComponentDimension::Requires3D,
    );
    descriptor.fields = fields;
    descriptor
}

fn dimensioned_component_display_name(
    name: &'static str,
    display_name: &'static str,
) -> &'static str {
    if name.ends_with("2D") || name.ends_with("3D") {
        name
    } else {
        display_name
    }
}

fn field(
    name: &'static str,
    display_name: &'static str,
    ty: desc::FieldType,
) -> desc::FieldDescriptor {
    desc::FieldDescriptor::new(name, display_name, ty)
}

/// A `u32` collision-layer mask. The `Flags` attribute marks the field as a
/// 32-bit bitmask so the inspector renders the layer-mask checklist (decoding
/// authored layer names) instead of a raw integer field. The same attribute
/// name backs the C# `[Flags]` script-field mapping, so both share one widget.
fn layer_mask_field(name: &'static str, display_name: &'static str) -> desc::FieldDescriptor {
    let mut descriptor = field(name, display_name, desc::FieldType::U32);
    descriptor
        .attributes
        .push(desc::FieldAttribute::marker("Flags"));
    descriptor
}

fn combine_mode_field(name: &'static str, display_name: &'static str) -> desc::FieldDescriptor {
    field(
        name,
        display_name,
        desc::FieldType::Enum {
            variants: vec![
                "Average".to_string(),
                "Minimum".to_string(),
                "Maximum".to_string(),
                "Multiply".to_string(),
            ],
        },
    )
}

fn custom_ref(key: &'static str) -> desc::FieldType {
    desc::FieldType::Custom {
        descriptor: desc::DescriptorRef::new(desc::DescriptorKey::new(key).unwrap()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physics_descriptors_use_physics3d_keys() {
        let mut registry = NodeComponentRegistry::new();
        register_collider_descriptor(&mut registry);
        register_collider_props_descriptor(&mut registry);
        register_rigidbody_descriptor(&mut registry);
        register_character_controller_descriptor(&mut registry);

        for key in [
            "acacia.physics3d.Collider3D",
            "acacia.physics3d.ColliderProps",
            "acacia.physics3d.Rigidbody3D",
            "acacia.physics3d.CharacterController3D",
        ] {
            let key = desc::DescriptorKey::new(key).unwrap();
            assert!(registry.get_by_descriptor_key(&key).is_some());
        }
    }
}
