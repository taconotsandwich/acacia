//! TOML node-descriptor registration for `Rigidbody2D`, `Collider2D`, and
//! `ColliderProps2D`.
//!
//! Rigidbody2D and ColliderProps2D use `register_with_default_component_descriptor`
//! with explicit field metadata so the encoder can map serialized fields to
//! stable field ids. Collider2D uses a hand-written deserializer for its
//! `circle`, `box`, `capsule`, `polygon`, and `edge` shape tags.

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::ComponentTypeId;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use crate::components::{CharacterController2D, Collider2D, ColliderProps2D, Rigidbody2D};
use crate::layers::Layers2D;

pub fn register_rigidbody_descriptor_2d(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<Rigidbody2D>(
        "Rigidbody2D",
        physics2d_descriptor(
            "Rigidbody2D",
            "Rigidbody 2D",
            vec![
                field(
                    "body_type",
                    "Body Type",
                    desc::enum_field_type!(vec![
                        "dynamic".to_string(),
                        "kinematic".to_string(),
                        "static".to_string(),
                    ]),
                ),
                field("gravity_scale", "Gravity Scale", desc::FieldType::F32),
                field("linear_damping", "Linear Damping", desc::FieldType::F32),
                field("angular_damping", "Angular Damping", desc::FieldType::F32),
                field("freeze_rotation", "Freeze Rotation", desc::FieldType::Bool),
                field(
                    "freeze_position",
                    "Freeze Position",
                    custom_ref("acacia.physics2d.BVec2"),
                ),
                field("ccd_enabled", "CCD Enabled", desc::FieldType::Bool),
                field("mass_override", "Mass Override", desc::FieldType::F32),
                layer_mask_field("world", "World"),
                field(
                    "interpolation",
                    "Interpolation",
                    desc::enum_field_type!(vec!["none".to_string(), "interpolate".to_string(),]),
                ),
            ],
        ),
    );
}

pub fn register_layers2d_descriptor_2d(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<Layers2D>(
        "Layers2D",
        physics2d_descriptor(
            "Layers2D",
            "Layers 2D",
            vec![layer_mask_field("bits", "Bits")],
        ),
    );
}

pub fn register_collider_props_descriptor_2d(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<ColliderProps2D>(
        "ColliderProps2D",
        physics2d_descriptor(
            "ColliderProps2D",
            "Collider Props 2D",
            vec![
                field("offset", "Offset", desc::FieldType::Vec2),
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

pub fn register_character_controller_descriptor_2d(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<CharacterController2D>(
        "CharacterController2D",
        physics2d_descriptor(
            "CharacterController2D",
            "Character Controller 2D",
            vec![
                field(
                    "shape",
                    "Shape",
                    custom_ref("acacia.physics2d.CharacterShape2D"),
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
                    acacia_binary::from_value(value.clone()).map_err(|e| {
                        NodeError::ComponentDeserialize {
                            component: "Collider2D".to_string(),
                            message: e.to_string(),
                        }
                    })?;
                world.add_component(entity, component);
                Ok(())
            }
            other => Err(NodeError::ComponentDeserialize {
                component: "Collider2D".to_string(),
                message: format!(
                    "unknown shape '{other}' (expected circle, box, capsule, polygon, or edge)"
                ),
            }),
        }
    });

    let component_descriptor = physics2d_descriptor(
        "Collider2D",
        "Collider 2D",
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
            field("a", "Endpoint A", desc::FieldType::Vec2),
            field("b", "Endpoint B", desc::FieldType::Vec2),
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

fn physics2d_descriptor(
    name: &'static str,
    _display_name: &'static str,
    fields: Vec<desc::FieldDescriptor>,
) -> desc::ComponentDescriptor {
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new(format!("acacia.physics2d.{name}")).unwrap(),
        name,
        if name.ends_with("2D") || name.ends_with("3D") {
            name
        } else {
            _display_name
        },
        desc::ComponentCategory::Physics,
        desc::ComponentClassification::authoring(),
        // The 2D physics family (colliders, rigidbody, character controller,
        // collision layers) simulates in 2D world space.
        desc::ComponentDimension::Requires2D,
    );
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
            .push(desc::FieldAttribute::marker("Flags"));
        descriptor
    };
    descriptor
}

fn custom_ref(key: &'static str) -> desc::FieldType {
    desc::FieldType::Custom {
        descriptor: desc::DescriptorRef::new(desc::DescriptorKey::new(key).unwrap()),
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::material::CombineMode2D;
    use acacia_ecs::World;

    /// Smoke test for the Stage 4 `material` sub-table on `ColliderProps2D`.
    /// Hydrates a `ColliderProps2D` component from a TOML string via the
    /// registered node-descriptor deserialize fn and asserts every material
    /// field (friction, restitution, and both combine modes) round-trips
    /// correctly. Required by CONTRIBUTING §"Before Opening A Pull Request"
    /// (runtime-loading smoke test for descriptor changes).
    #[test]
    fn physics_material_2d_loads_from_node_descriptor() {
        let mut world = World::new();
        world.register_component::<ColliderProps2D>("ColliderProps2D");

        let mut registry = NodeComponentRegistry::new();
        register_collider_props_descriptor_2d(&mut registry);

        let toml_src = r#"
offset = [0.25, -0.5]
is_trigger = false
density = 2.0
contact_skin = 0.01

[material]
friction = 0.75
restitution = 0.4
friction_combine = "Maximum"
restitution_combine = "Multiply"
"#;
        let value: acacia_binary::Value =
            toml::from_str(toml_src).expect("parse ColliderProps2D TOML");

        let descriptor = registry
            .get_by_name("ColliderProps2D")
            .expect("ColliderProps2D descriptor must be registered");
        let entity = world.spawn();
        (descriptor.deserialize_fn)(&mut world, entity, &value)
            .expect("deserialize ColliderProps2D from TOML");

        let props = world
            .get_component::<ColliderProps2D>(entity)
            .expect("ColliderProps2D must be inserted");
        assert!((props.material.friction - 0.75).abs() < f32::EPSILON);
        assert!((props.material.restitution - 0.4).abs() < f32::EPSILON);
        assert_eq!(props.material.friction_combine, CombineMode2D::Maximum);
        assert_eq!(props.material.restitution_combine, CombineMode2D::Multiply);
    }

    #[test]
    fn collider_2d_rejects_unknown_shapes_without_inserting_a_component() {
        let mut world = World::new();
        world.register_component::<Collider2D>("Collider2D");
        let mut registry = NodeComponentRegistry::new();
        register_collider_descriptor_2d(&mut registry);
        let descriptor = registry.get_by_name("Collider2D").unwrap();
        let entity = world.spawn();
        let mut fields = acacia_binary::Table::new();
        fields.insert(
            "shape".to_string(),
            acacia_binary::Value::String("future_shape".to_string()),
        );

        let error =
            (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(fields))
                .unwrap_err();

        assert!(error.to_string().contains("unknown shape 'future_shape'"));
        assert!(world.get_component::<Collider2D>(entity).is_none());
    }
}
