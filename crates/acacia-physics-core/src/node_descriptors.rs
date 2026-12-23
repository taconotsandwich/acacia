//! Shared descriptor construction helpers for 2D and 3D physics components.

use acacia_api_desc as desc;

pub fn physics_component_descriptor(
    key_prefix: &str,
    dimension: desc::ComponentDimension,
    name: &'static str,
    _display_name: &'static str,
    icon: &'static str,
    fields: Vec<desc::FieldDescriptor>,
) -> desc::ComponentDescriptor {
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new(format!("{key_prefix}.{name}")).unwrap(),
        name,
        if name.ends_with("2D") || name.ends_with("3D") {
            name
        } else {
            _display_name
        },
        desc::ComponentCategory::Physics,
        desc::ComponentClassification::authoring(),
        dimension,
    )
    .with_icon(icon);
    descriptor.fields = fields;
    descriptor
}

pub fn field(name: &'static str, _display_name: &'static str, ty: desc::FieldType) -> desc::FieldDescriptor {
    desc::field_descriptor!(name, _display_name, ty)
}

/// Bitmask `u32` collision-layer field rendered with the layer-mask picker.
pub fn layer_mask_field(name: &'static str, display_name: &'static str) -> desc::FieldDescriptor {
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

pub fn combine_mode_field(name: &'static str, display_name: &'static str) -> desc::FieldDescriptor {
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

pub fn custom_ref(key: &'static str) -> desc::FieldType {
    desc::FieldType::Custom {
        descriptor: desc::DescriptorRef::new(desc::DescriptorKey::new(key).unwrap()),
    }
}

/// Fields of a dimension's collider: the `shape` table, holding the shape
/// `type` tag and the union of every shape's fields, then the properties every
/// shape shares.
pub fn collider_fields(
    shape_fields: Vec<desc::FieldDescriptor>,
    offset_ty: desc::FieldType,
) -> Vec<desc::FieldDescriptor> {
    vec![
        field("shape", "Shape", desc::FieldType::Table { fields: shape_fields }),
        field("is_trigger", "Is Trigger", desc::FieldType::Bool),
        field("friction", "Friction", desc::FieldType::F32),
        field("restitution", "Restitution", desc::FieldType::F32),
        combine_mode_field("friction_combine", "Friction Combine"),
        combine_mode_field("restitution_combine", "Restitution Combine"),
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
        field("offset", "Offset", offset_ty),
        field("density", "Density", desc::FieldType::F32),
        field("contact_skin", "Contact Skin", desc::FieldType::F32),
    ]
}

pub fn character_controller_fields(shape_key: &'static str) -> Vec<desc::FieldDescriptor> {
    vec![
        field("shape", "Shape", custom_ref(shape_key)),
        field("skin_width", "Skin Width", desc::FieldType::F32),
        field("slope_limit", "Slope Limit", desc::FieldType::F32),
        field("step_height", "Step Height", desc::FieldType::F32),
        field("snap_to_ground", "Snap To Ground", desc::FieldType::F32),
        layer_mask_field("layers", "Layers"),
        field("max_iterations", "Max Iterations", desc::FieldType::U32),
    ]
}

pub fn common_rigidbody_fields(
    _body_type_variants: Vec<String>,
    freeze_rotation_ty: desc::FieldType,
    freeze_position_key: &'static str,
) -> Vec<desc::FieldDescriptor> {
    vec![
        field("body_type", "Body Type", desc::enum_field_type!(_body_type_variants)),
        field("gravity_scale", "Gravity Scale", desc::FieldType::F32),
        field("linear_damping", "Linear Damping", desc::FieldType::F32),
        field("angular_damping", "Angular Damping", desc::FieldType::F32),
        field("freeze_rotation", "Freeze Rotation", freeze_rotation_ty),
        field("freeze_position", "Freeze Position", custom_ref(freeze_position_key)),
        field("ccd_enabled", "CCD Enabled", desc::FieldType::Bool),
        field("mass_override", "Mass Override", desc::FieldType::F32),
    ]
}
