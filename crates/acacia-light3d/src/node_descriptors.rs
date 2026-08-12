//! Node serialization descriptors for the 3D light components.
//!
//! The descriptor keys stay in the `acacia.render3d.*` namespace: they are
//! authored node-file data, so the crate boundary a component lives behind
//! never renames them. `acacia-light2d` keeps its `acacia.render2d.*` keys for
//! the same reason.

use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;

use crate::components::{DirectionalLight3D, PointLight3D, SpotLight3D};

pub fn register_directional_light_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<DirectionalLight3D>(
        "DirectionalLight3D",
        render_descriptor(
            "DirectionalLight3D",
            "Directional Light",
            vec![
                field("color", "Color", desc::FieldType::Color),
                field("intensity", "Intensity (lx)", desc::FieldType::F32),
                field("enabled", "Enabled", desc::FieldType::Bool),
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
            vec![
                field("color", "Color", desc::FieldType::Color),
                field("intensity", "Intensity (lm)", desc::FieldType::F32),
                field("range", "Range", desc::FieldType::F32),
                field("enabled", "Enabled", desc::FieldType::Bool),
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
            vec![
                field("color", "Color", desc::FieldType::Color),
                field("intensity", "Intensity (lm)", desc::FieldType::F32),
                field("range", "Range", desc::FieldType::F32),
                field("inner_angle", "Inner Angle", desc::FieldType::F32),
                field("outer_angle", "Outer Angle", desc::FieldType::F32),
                field("enabled", "Enabled", desc::FieldType::Bool),
            ],
        ),
    );
}

fn render_descriptor(
    name: &'static str,
    _display_name: &'static str,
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
    );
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
mod tests {
    use super::*;

    #[test]
    fn light_descriptors_use_render3d_keys() {
        let mut registry = NodeComponentRegistry::new();
        register_directional_light_descriptor(&mut registry);
        register_point_light_descriptor(&mut registry);
        register_spot_light_descriptor(&mut registry);

        for key in [
            "acacia.render3d.DirectionalLight3D",
            "acacia.render3d.PointLight3D",
            "acacia.render3d.SpotLight3D",
        ] {
            let key = desc::DescriptorKey::new(key).unwrap();
            assert!(registry.get_by_descriptor_key(&key).is_some());
        }
    }
}
