use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;

use crate::{Atmosphere, SkyCubemap, VolumetricClouds, VolumetricFog};

/// Register the authoring descriptor of [`Atmosphere`], once.
pub fn register_atmosphere_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("Atmosphere").is_some() {
        return;
    }
    registry.register_with_default_component_descriptor::<Atmosphere>(
        "Atmosphere",
        atmosphere_descriptor(),
    );
}

fn atmosphere_descriptor() -> desc::ComponentDescriptor {
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.environment.Atmosphere").unwrap(),
        "Atmosphere",
        "Atmosphere",
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    )
    .with_icon(desc::EditorIcons::SUN);
    descriptor.fields = vec![
        desc::field_descriptor!("sea_level", "Sea Level", desc::FieldType::F32),
        desc::field_descriptor!("planet_radius", "Planet Radius", desc::FieldType::F32),
        desc::field_descriptor!("thickness", "Thickness", desc::FieldType::F32),
        desc::field_descriptor!("rayleigh", "Rayleigh", desc::FieldType::Vec3),
        desc::field_descriptor!("mie", "Mie", desc::FieldType::Vec3),
        desc::field_descriptor!("ozone", "Ozone", desc::FieldType::Vec3),
        desc::field_descriptor!("haze", "Haze", desc::FieldType::F32),
        desc::field_descriptor!("ground_albedo", "Ground Albedo", desc::FieldType::Vec3),
    ];
    descriptor
}

/// Register the authoring descriptor of [`SkyCubemap`], once.
pub fn register_sky_cubemap_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("SkyCubemap").is_some() {
        return;
    }
    registry.register_with_default_component_descriptor::<SkyCubemap>(
        "SkyCubemap",
        sky_cubemap_descriptor(),
    );
}

fn sky_cubemap_descriptor() -> desc::ComponentDescriptor {
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.environment.SkyCubemap").unwrap(),
        "SkyCubemap",
        "Sky Cubemap",
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    )
    .with_icon(desc::EditorIcons::CUBE);
    descriptor.fields = vec![
        face("positive_x", "Positive X"),
        face("negative_x", "Negative X"),
        face("positive_y", "Positive Y"),
        face("negative_y", "Negative Y"),
        face("positive_z", "Positive Z"),
        face("negative_z", "Negative Z"),
        desc::field_descriptor!("luminance", "Luminance", desc::FieldType::F32),
        desc::field_descriptor!("rotation", "Rotation", desc::FieldType::F32),
    ];
    descriptor
}

/// A cubemap face. Declaring it a texture reference is what makes the node
/// loader fetch the face with the node and the inspector offer textures.
fn face(name: &'static str, _display_name: &'static str) -> desc::FieldDescriptor {
    desc::field_descriptor!(
        name,
        _display_name,
        desc::FieldType::AssetRef {
            asset_type: Some(desc::DescriptorRef::new(
                desc::DescriptorKey::new("acacia.image.texture").unwrap(),
            )),
        }
    )
}

/// Register the cloud layer's authoring descriptor.
pub fn register_clouds_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("VolumetricClouds").is_some() {
        return;
    }
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.environment.VolumetricClouds").unwrap(),
        "VolumetricClouds",
        "Volumetric Clouds",
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    )
    .with_icon(desc::EditorIcons::SUN);
    descriptor.fields = vec![
        desc::field_descriptor!("bottom_altitude", "Bottom Altitude", desc::FieldType::F32),
        desc::field_descriptor!("thickness", "Thickness", desc::FieldType::F32),
        desc::field_descriptor!("coverage", "Coverage", desc::FieldType::F32),
        desc::field_descriptor!("cloud_type", "Cloud Type", desc::FieldType::F32),
        desc::field_descriptor!("extinction", "Extinction", desc::FieldType::F32),
        desc::field_descriptor!(
            "scattering_albedo",
            "Scattering Albedo",
            desc::FieldType::F32
        ),
        desc::field_descriptor!("wind", "Wind", desc::FieldType::Vec2),
        face("weather_map", "Weather Map"),
        desc::field_descriptor!("cast_shadows", "Cast Shadows", desc::FieldType::Bool),
    ];
    registry.register_with_default_component_descriptor::<VolumetricClouds>(
        "VolumetricClouds",
        descriptor,
    );
}

/// Register the scene fog's authoring fields.
pub fn register_fog_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("VolumetricFog").is_some() {
        return;
    }
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.environment.VolumetricFog").unwrap(),
        "VolumetricFog",
        "Volumetric Fog",
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    );
    descriptor.fields = vec![
        desc::field_descriptor!("density", "Density", desc::FieldType::F32),
        desc::field_descriptor!("scattering", "Scattering", desc::FieldType::F32),
        desc::field_descriptor!("absorption", "Absorption", desc::FieldType::F32),
        desc::field_descriptor!("anisotropy", "Anisotropy", desc::FieldType::F32),
    ];
    registry
        .register_with_default_component_descriptor::<VolumetricFog>("VolumetricFog", descriptor);
}

#[cfg(test)]
#[path = "tests/node_descriptor/mod.rs"]
mod tests;
