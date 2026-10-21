use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;

use crate::{Buoyancy, WaterSurface};

/// Register the authoring descriptor of [`WaterSurface`], once.
pub fn register_water_surface_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("WaterSurface").is_some() {
        return;
    }
    registry.register_with_default_component_descriptor::<WaterSurface>(
        "WaterSurface",
        water_surface_descriptor(),
    );
}

/// Register the authoring descriptor of [`Buoyancy`], once.
pub fn register_buoyancy_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("Buoyancy").is_some() {
        return;
    }
    registry
        .register_with_default_component_descriptor::<Buoyancy>("Buoyancy", buoyancy_descriptor());
}

fn water_surface_descriptor() -> desc::ComponentDescriptor {
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.water.WaterSurface").unwrap(),
        "WaterSurface",
        "Water Surface",
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    )
    .with_icon(desc::EditorIcons::SIGNAL);
    descriptor.fields = vec![
        desc::field_descriptor!(
            "kind",
            "Kind",
            desc::enum_field_type!(vec!["ocean".to_string(), "lake".to_string()])
        ),
        desc::field_descriptor!("wind_speed", "Wind Speed", desc::FieldType::F32),
        desc::field_descriptor!("wind_direction", "Wind Direction", desc::FieldType::F32),
        desc::field_descriptor!("fetch", "Fetch", desc::FieldType::F32),
        desc::field_descriptor!("choppiness", "Choppiness", desc::FieldType::F32),
        desc::field_descriptor!("seed", "Seed", desc::FieldType::U32),
        desc::field_descriptor!("absorption", "Absorption", desc::FieldType::Vec3),
        desc::field_descriptor!("scattering", "Scattering", desc::FieldType::Vec3),
        desc::field_descriptor!("footprint", "Footprint", desc::FieldType::Vec2),
    ];
    descriptor
}

fn buoyancy_descriptor() -> desc::ComponentDescriptor {
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.water.Buoyancy").unwrap(),
        "Buoyancy",
        "Buoyancy",
        desc::ComponentCategory::Physics,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    )
    .with_icon(desc::EditorIcons::ARROWS_POINTING_OUT);
    descriptor.fields = vec![
        desc::field_descriptor!("center", "Center", desc::FieldType::Vec3),
        desc::field_descriptor!("size", "Size", desc::FieldType::Vec3),
        desc::field_descriptor!("resolution", "Resolution", desc::FieldType::U32),
        desc::field_descriptor!("water_density", "Water Density", desc::FieldType::F32),
        desc::field_descriptor!("drag", "Drag", desc::FieldType::F32),
    ];
    descriptor
}

#[cfg(test)]
#[path = "tests/node_descriptor/mod.rs"]
mod tests;
