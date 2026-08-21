use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;

use crate::ClothData;

pub fn register_cloth_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("Cloth").is_some() {
        return;
    }
    registry.register_with_default_component_descriptor::<ClothData>("Cloth", cloth_descriptor());
}

fn cloth_descriptor() -> desc::ComponentDescriptor {
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.cloth.Cloth").unwrap(),
        "Cloth",
        "Cloth",
        desc::ComponentCategory::Custom("cloth".to_string()),
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    );
    descriptor.fields = vec![
        // The geometry source comes first: without it the component has nothing
        // to simulate. Declaring it as an `AssetRef` is what makes the node
        // loader fetch the mesh as a dependency of the node -- the collector
        // reads the descriptor's field type, not the Rust one.
        field(
            "mesh",
            "Mesh",
            desc::FieldType::AssetRef { asset_type: None },
        ),
        field(
            "coefficients",
            "Coefficients",
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::Table {
                    fields: vec![
                        field("max_distance", "Max Distance", desc::FieldType::F32),
                        field(
                            "collision_sphere_distance",
                            "Collision Sphere Distance",
                            desc::FieldType::F32,
                        ),
                    ],
                }),
            },
        ),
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
    _display_name: &'static str,
    ty: desc::FieldType,
) -> desc::FieldDescriptor {
    desc::field_descriptor!(name, _display_name, ty)
}

#[cfg(test)]
#[path = "tests/node_descriptor/mod.rs"]
mod tests;
