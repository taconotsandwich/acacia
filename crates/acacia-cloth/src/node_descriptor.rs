use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;

use crate::ClothData;

pub fn register_cloth_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("Cloth3D").is_some() {
        return;
    }
    registry.register_with_default_component_descriptor::<ClothData>("Cloth3D", cloth_descriptor());
}

fn cloth_descriptor() -> desc::ComponentDescriptor {
    let mut descriptor = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new("acacia.cloth.Cloth3D").unwrap(),
        "Cloth3D",
        "Cloth3D",
        desc::ComponentCategory::Custom("cloth".to_string()),
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    );
    descriptor.fields = vec![
        field(
            "stretch_stiffness",
            "Stretch Stiffness",
            desc::FieldType::F32,
        ),
        field("bend_stiffness", "Bend Stiffness", desc::FieldType::F32),
        field("damping", "Damping", desc::FieldType::F32),
        field(
            "external_acceleration",
            "External Acceleration",
            desc::FieldType::Vec3,
        ),
        field("use_gravity", "Use Gravity", desc::FieldType::Bool),
        field("gravity", "Gravity", desc::FieldType::Vec3),
        field("friction", "Friction", desc::FieldType::F32),
        field(
            "self_collision_distance",
            "Self Collision Distance",
            desc::FieldType::F32,
        ),
        field(
            "world_collision_distance",
            "World Collision Distance",
            desc::FieldType::F32,
        ),
        field("solver_frequency", "Solver Frequency", desc::FieldType::U32),
    ];
    descriptor
}

fn field(
    name: &'static str,
    display_name: &'static str,
    ty: desc::FieldType,
) -> desc::FieldDescriptor {
    desc::FieldDescriptor::new(name, display_name, ty)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_cloth3d_once() {
        let mut registry = NodeComponentRegistry::new();
        register_cloth_descriptor(&mut registry);
        register_cloth_descriptor(&mut registry);

        let descriptor = registry
            .get_by_name("Cloth3D")
            .expect("Cloth3D descriptor is registered");
        assert_eq!(
            descriptor.component_descriptor.dimension,
            desc::ComponentDimension::Requires3D
        );
        assert!(descriptor
            .component_descriptor
            .fields
            .iter()
            .any(|field| field.name == "solver_frequency"));
    }
}
