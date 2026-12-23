use acacia_api_desc as desc;
use acacia_node::node_component::with_entity_ref_list;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry};

use crate::Cloth;

/// Register `Cloth`'s descriptor and codecs. Its `colliders` save as node ids
/// and load back as the entities those nodes are.
pub fn register_cloth_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("Cloth").is_some() {
        return;
    }
    let registration = NodeComponentDescriptor::serde_with_default::<Cloth>("Cloth", cloth_descriptor());
    registry.register_custom(with_entity_ref_list::<Cloth>(
        registration,
        "colliders",
        |cloth| cloth.colliders.as_slice(),
        |cloth, colliders| cloth.colliders = colliders,
    ));
}

fn cloth_descriptor() -> desc::ComponentDescriptor {
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.cloth.Cloth").unwrap(),
        "Cloth",
        "Cloth",
        desc::ComponentCategory::Custom("cloth".to_string()),
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    )
    .with_icon(desc::EditorIcons::SWATCH);
    descriptor.fields = vec![
        // The geometry source comes first: without it the component has nothing
        // to simulate. Declaring it as an `AssetRef` is what makes the node
        // loader fetch the mesh as a dependency of the node -- the collector
        // reads the descriptor's field type, not the Rust one.
        field("mesh", "Mesh", desc::FieldType::AssetRef { asset_type: None }),
        hidden_runtime_field(
            "particles",
            "Particles",
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::Table {
                    fields: vec![
                        field("position", "Position", desc::FieldType::Vec3),
                        field("prev_position", "Previous Position", desc::FieldType::Vec3),
                        field("velocity", "Velocity", desc::FieldType::Vec3),
                        field("inv_mass", "Inverse Mass", desc::FieldType::F32),
                    ],
                }),
            },
        ),
        hidden_runtime_field(
            "stretch_constraints",
            "Stretch Constraints",
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::Table {
                    fields: vec![
                        field("p1", "Particle 1", desc::FieldType::U64),
                        field("p2", "Particle 2", desc::FieldType::U64),
                        field("rest_length", "Rest Length", desc::FieldType::F32),
                    ],
                }),
            },
        ),
        hidden_runtime_field(
            "bend_constraints",
            "Bend Constraints",
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::Table {
                    fields: vec![
                        field("p1", "Particle 1", desc::FieldType::U64),
                        field("p2", "Particle 2", desc::FieldType::U64),
                        field("p3", "Particle 3", desc::FieldType::U64),
                        field("p4", "Particle 4", desc::FieldType::U64),
                        field("rest_angle", "Rest Angle", desc::FieldType::F32),
                    ],
                }),
            },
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
        field("stretch_stiffness", "Stretch Stiffness", desc::FieldType::F32),
        field("bend_stiffness", "Bend Stiffness", desc::FieldType::F32),
        field("damping", "Damping", desc::FieldType::F32),
        field("external_acceleration", "External Acceleration", desc::FieldType::Vec3),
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
        // Nodes whose sphere or capsule `Collider3D` the cloth collides with.
        field(
            "colliders",
            "Colliders",
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::EntityRef),
            },
        ),
        field("solver_frequency", "Solver Frequency", desc::FieldType::U32),
    ];
    descriptor
}

fn field(name: &'static str, _display_name: &'static str, ty: desc::FieldType) -> desc::FieldDescriptor {
    desc::field_descriptor!(name, _display_name, ty)
}

fn hidden_runtime_field(name: &'static str, display_name: &'static str, ty: desc::FieldType) -> desc::FieldDescriptor {
    let mut field = field(name, display_name, ty);
    field.visibility = desc::FieldVisibility::hidden_runtime();
    field
}

#[cfg(test)]
#[path = "tests/node_descriptor/mod.rs"]
mod tests;
