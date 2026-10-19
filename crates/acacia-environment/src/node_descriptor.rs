use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;

use crate::Atmosphere;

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

#[cfg(test)]
#[path = "tests/node_descriptor/mod.rs"]
mod tests;
