//! Node serialization descriptors for the 3D light components.
//!
//! The descriptor keys stay in the `acacia.render3d.*` namespace: they are
//! authored node-file data, so the crate boundary a component lives behind
//! never renames them. `acacia-light2d` keeps its `acacia.render2d.*` keys for
//! the same reason.

use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;

use crate::components::{DirectionalLight3D, PointLight3D, SpotLight3D};
use crate::{DiscLight, RectLight};

pub(crate) fn register_rect_light_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<RectLight>(
        "RectLight",
        render_descriptor(
            "RectLight",
            "Rect Light",
            desc::EditorIcons::LIGHT_BULB,
            area_fields(field("size", "Size (m)", desc::FieldType::Vec2)),
        ),
    );
}

pub(crate) fn register_disc_light_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<DiscLight>(
        "DiscLight",
        render_descriptor(
            "DiscLight",
            "Disc Light",
            desc::EditorIcons::LIGHT_BULB,
            area_fields(field("radius", "Radius (m)", desc::FieldType::F32)),
        ),
    );
}

fn area_fields(shape: desc::FieldDescriptor) -> Vec<desc::FieldDescriptor> {
    vec![
        field("color", "Color", desc::FieldType::Color),
        field("intensity", "Intensity (lm)", desc::FieldType::F32),
        shape,
        field("casts_shadows", "Casts Shadows", desc::FieldType::Bool),
        field("contact_shadows", "Contact Shadows", desc::FieldType::Bool),
        field(
            "shadow_resolution",
            "Shadow Resolution",
            desc::FieldType::U32,
        ),
    ]
}

pub fn register_directional_light_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<DirectionalLight3D>(
        "DirectionalLight3D",
        render_descriptor(
            "DirectionalLight3D",
            "Directional Light",
            desc::EditorIcons::SUN,
            vec![
                field(
                    "atmosphere_light",
                    "Atmosphere Light",
                    desc::enum_field_type!(vec![
                        "None".into(),
                        "Primary".into(),
                        "Secondary".into()
                    ]),
                ),
                field("color", "Color", desc::FieldType::Color),
                field("intensity", "Intensity (lx)", desc::FieldType::F32),
                field("casts_shadows", "Casts Shadows", desc::FieldType::Bool),
                field("contact_shadows", "Contact Shadows", desc::FieldType::Bool),
                field(
                    "angular_diameter",
                    "Angular Diameter (deg)",
                    desc::FieldType::F32,
                ),
                field(
                    "shadow_resolution",
                    "Shadow Resolution",
                    desc::FieldType::U32,
                ),
            ],
        ),
    );
}

pub fn register_point_light_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<PointLight3D>(
        "PointLight3D",
        render_descriptor(
            "PointLight3D",
            "Point Light",
            desc::EditorIcons::LIGHT_BULB,
            vec![
                field("color", "Color", desc::FieldType::Color),
                field("intensity", "Intensity (lm)", desc::FieldType::F32),
                field("range", "Range", desc::FieldType::F32),
                field("casts_shadows", "Casts Shadows", desc::FieldType::Bool),
                field("contact_shadows", "Contact Shadows", desc::FieldType::Bool),
                field("source_radius", "Source Radius (m)", desc::FieldType::F32),
                field(
                    "shadow_resolution",
                    "Shadow Resolution",
                    desc::FieldType::U32,
                ),
            ],
        ),
    );
}

pub fn register_spot_light_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<SpotLight3D>(
        "SpotLight3D",
        render_descriptor(
            "SpotLight3D",
            "Spot Light",
            desc::EditorIcons::LIGHT_BULB,
            vec![
                field("color", "Color", desc::FieldType::Color),
                field("intensity", "Intensity (lm)", desc::FieldType::F32),
                field("range", "Range", desc::FieldType::F32),
                field("inner_angle", "Inner Angle", desc::FieldType::F32),
                field("outer_angle", "Outer Angle", desc::FieldType::F32),
                field("casts_shadows", "Casts Shadows", desc::FieldType::Bool),
                field("contact_shadows", "Contact Shadows", desc::FieldType::Bool),
                field("source_radius", "Source Radius (m)", desc::FieldType::F32),
                field(
                    "shadow_resolution",
                    "Shadow Resolution",
                    desc::FieldType::U32,
                ),
            ],
        ),
    );
}

fn render_descriptor(
    name: &'static str,
    _display_name: &'static str,
    icon: &'static str,
    fields: Vec<desc::FieldDescriptor>,
) -> desc::ComponentDescriptor {
    #[cfg(feature = "authoring")]
    let _display_name = dimensioned_component_display_name(name, _display_name);
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new(format!("acacia.render3d.{name}")).unwrap(),
        name,
        _display_name,
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        // A light shines from a world position, so it requires a 3D node.
        desc::ComponentDimension::Requires3D,
    )
    .with_icon(icon);
    descriptor.fields = fields;
    descriptor
}

#[cfg(feature = "authoring")]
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
    _display_name: &'static str,
    ty: desc::FieldType,
) -> desc::FieldDescriptor {
    desc::field_descriptor!(name, _display_name, ty)
}

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;
