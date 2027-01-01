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
    let mut fields = area_fields(field("size", "Size (m)", desc::FieldType::Vec2));
    fields.push(cookie_texture_field());
    registry.register_with_default_component_descriptor::<RectLight>(
        "RectLight",
        render_descriptor("RectLight", "Rect Light", desc::EditorIcons::LIGHT_BULB, fields),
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
        field("use_color_temperature", "Use Color Temperature", desc::FieldType::Bool),
        field("color_temperature", "Color Temperature (K)", desc::FieldType::F32),
        shape,
        field("casts_shadows", "Casts Shadows", desc::FieldType::Bool),
        field("contact_shadows", "Contact Shadows", desc::FieldType::Bool),
        field("shadow_resolution", "Shadow Resolution", desc::FieldType::U32),
        shadow_bias_field(),
        layer_mask_field(),
        bake_mode_field(),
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
                    desc::enum_field_type!(vec!["None".into(), "Primary".into(), "Secondary".into()]),
                ),
                field("color", "Color", desc::FieldType::Color),
                field("intensity", "Intensity (lx)", desc::FieldType::F32),
                field("use_color_temperature", "Use Color Temperature", desc::FieldType::Bool),
                field("color_temperature", "Color Temperature (K)", desc::FieldType::F32),
                field("casts_shadows", "Casts Shadows", desc::FieldType::Bool),
                field("contact_shadows", "Contact Shadows", desc::FieldType::Bool),
                field("angular_diameter", "Angular Diameter (rad)", desc::FieldType::F32),
                field("shadow_resolution", "Shadow Resolution", desc::FieldType::U32),
                shadow_bias_field(),
                layer_mask_field(),
                bake_mode_field(),
                field("volumetric_intensity", "Volumetric Intensity", desc::FieldType::F32),
                cookie_texture_field(),
                field("cookie_size", "Cookie Size (m)", desc::FieldType::Vec2),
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
                field("use_color_temperature", "Use Color Temperature", desc::FieldType::Bool),
                field("color_temperature", "Color Temperature (K)", desc::FieldType::F32),
                field("range", "Range", desc::FieldType::F32),
                field("casts_shadows", "Casts Shadows", desc::FieldType::Bool),
                field("contact_shadows", "Contact Shadows", desc::FieldType::Bool),
                field("source_radius", "Source Radius (m)", desc::FieldType::F32),
                field("shadow_resolution", "Shadow Resolution", desc::FieldType::U32),
                shadow_bias_field(),
                layer_mask_field(),
                bake_mode_field(),
                field("volumetric_intensity", "Volumetric Intensity", desc::FieldType::F32),
                cookie_texture_field(),
                texture_asset_field("ies_profile", "IES Profile"),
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
                field("use_color_temperature", "Use Color Temperature", desc::FieldType::Bool),
                field("color_temperature", "Color Temperature (K)", desc::FieldType::F32),
                field("range", "Range", desc::FieldType::F32),
                field("inner_angle", "Inner Angle", desc::FieldType::F32),
                field("outer_angle", "Outer Angle", desc::FieldType::F32),
                field("casts_shadows", "Casts Shadows", desc::FieldType::Bool),
                field("contact_shadows", "Contact Shadows", desc::FieldType::Bool),
                field("source_radius", "Source Radius (m)", desc::FieldType::F32),
                field("shadow_resolution", "Shadow Resolution", desc::FieldType::U32),
                shadow_bias_field(),
                layer_mask_field(),
                bake_mode_field(),
                field("volumetric_intensity", "Volumetric Intensity", desc::FieldType::F32),
                cookie_texture_field(),
                texture_asset_field("ies_profile", "IES Profile"),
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
fn dimensioned_component_display_name(name: &'static str, display_name: &'static str) -> &'static str {
    if name.ends_with("2D") || name.ends_with("3D") {
        name
    } else {
        display_name
    }
}

fn field(name: &'static str, _display_name: &'static str, ty: desc::FieldType) -> desc::FieldDescriptor {
    desc::field_descriptor!(name, _display_name, ty)
}

fn cookie_texture_field() -> desc::FieldDescriptor {
    let kind_field = field(
        "kind",
        "Kind",
        desc::enum_field_type!(vec!["Asset".into(), "RenderAsset".into()]),
    );
    #[cfg(feature = "authoring")]
    let kind_field = {
        let mut kind_field = kind_field;
        kind_field.default_value = Some(desc::DescriptorValue::new("Asset"));
        kind_field
    };
    field(
        "cookie",
        "Cookie",
        desc::FieldType::Table {
            fields: vec![
                kind_field,
                field("id", "Asset", desc::FieldType::AssetRef { asset_type: None }),
            ],
        },
    )
}

fn texture_asset_field(name: &'static str, display_name: &'static str) -> desc::FieldDescriptor {
    field(
        name,
        display_name,
        desc::FieldType::AssetRef {
            asset_type: Some(desc::DescriptorRef::new(
                desc::DescriptorKey::new("acacia.image.texture").unwrap(),
            )),
        },
    )
}

fn bake_mode_field() -> desc::FieldDescriptor {
    field(
        "bake_mode",
        "Bake Mode",
        desc::enum_field_type!(vec!["Mixed".into(), "Realtime".into(), "Baked".into()]),
    )
}

fn layer_mask_field() -> desc::FieldDescriptor {
    let field = desc::field_descriptor!("layer_mask", "Layer Mask", desc::FieldType::U32);
    #[cfg(feature = "authoring")]
    let field = {
        let mut field = field;
        field.attributes.push(desc::FieldAttribute::marker("RenderLayers"));
        field
    };
    field
}

fn defaulted_f32_field(name: &'static str, display_name: &'static str, _default: f64) -> desc::FieldDescriptor {
    let field = field(name, display_name, desc::FieldType::F32);
    #[cfg(feature = "authoring")]
    let field = {
        let mut field = field;
        field.default_value = Some(desc::DescriptorValue::new(_default));
        field
    };
    field
}

fn shadow_bias_field() -> desc::FieldDescriptor {
    field(
        "shadow_bias",
        "Shadow Bias",
        desc::FieldType::Table {
            fields: vec![
                defaulted_f32_field("depth", "Depth Bias", 0.005),
                defaulted_f32_field("slope", "Slope Bias", 1.5),
                defaulted_f32_field("normal", "Normal Bias", 0.02),
            ],
        },
    )
}

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;
