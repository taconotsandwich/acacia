//! Node descriptors for the 2D navigation components.

use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;

use crate::{NavMeshAgent2D, NavMeshObstacle2D, NavMeshSurface2D};

#[cfg(feature = "authoring")]
macro_rules! field_with_range {
    ($name:expr, $display_name:expr, $ty:expr, $min:expr, $max:expr $(,)?) => {{
        let mut descriptor = desc::field_descriptor!($name, $display_name, $ty);
        descriptor.attributes.push(desc::FieldAttribute {
            name: "Range".to_string(),
            arguments: serde_json::json!({ "min": $min, "max": $max }),
        });
        descriptor
    }};
}

#[cfg(not(feature = "authoring"))]
macro_rules! field_with_range {
    ($name:expr, $display_name:expr, $ty:expr, $min:expr, $max:expr $(,)?) => {
        desc::field_descriptor!($name, $display_name, $ty)
    };
}

pub fn register_nav_mesh_surface_2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<NavMeshSurface2D>(
        "NavMeshSurface2D",
        navigation2d_descriptor(
            "NavMeshSurface2D",
            vec![
                field(
                    "agent_type_ids",
                    "Agent Type IDs",
                    desc::FieldType::Array {
                        element: Box::new(desc::FieldType::U32),
                    },
                ),
                field("area_override", "Area Override", desc::FieldType::U32),
                field(
                    "collect_children",
                    "Collect Children",
                    desc::FieldType::Bool,
                ),
            ],
        ),
    );
}

pub fn register_nav_mesh_agent_2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<NavMeshAgent2D>(
        "NavMeshAgent2D",
        navigation2d_descriptor(
            "NavMeshAgent2D",
            vec![
                field("agent_type_id", "Agent Type ID", desc::FieldType::U32),
                field_with_range!("speed", "Speed", desc::FieldType::F32, 0.0, 20.0),
                field_with_range!(
                    "angular_speed",
                    "Angular Speed",
                    desc::FieldType::F32,
                    0.0,
                    720.0,
                ),
                field_with_range!(
                    "acceleration",
                    "Acceleration",
                    desc::FieldType::F32,
                    0.0,
                    30.0,
                ),
                field_with_range!(
                    "stopping_distance",
                    "Stopping Distance",
                    desc::FieldType::F32,
                    0.0,
                    2.0,
                ),
                field_with_range!("radius", "Radius", desc::FieldType::F32, 0.0, 5.0),
                field(
                    "avoidance_enabled",
                    "Avoidance Enabled",
                    desc::FieldType::Bool,
                ),
                field_with_range!(
                    "avoidance_priority",
                    "Avoidance Priority",
                    desc::FieldType::U32,
                    0.0,
                    99.0,
                ),
                field("auto_braking", "Auto Braking", desc::FieldType::Bool),
            ],
        ),
    );
}

pub fn register_nav_mesh_obstacle_2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<NavMeshObstacle2D>(
        "NavMeshObstacle2D",
        navigation2d_descriptor(
            "NavMeshObstacle2D",
            vec![
                field(
                    "shape",
                    "Shape",
                    desc::FieldType::Custom {
                        descriptor: desc::DescriptorRef::new(
                            desc::DescriptorKey::new("acacia.navigation2d.ObstacleShape2D")
                                .unwrap(),
                        ),
                    },
                ),
                field("carve", "Carve", desc::FieldType::Bool),
                field_with_range!(
                    "carve_move_threshold",
                    "Carve Move Threshold",
                    desc::FieldType::F32,
                    0.0,
                    5.0,
                ),
            ],
        ),
    );
}

fn navigation2d_descriptor(
    name: &'static str,
    fields: Vec<desc::FieldDescriptor>,
) -> desc::ComponentDescriptor {
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new(format!("acacia.navigation2d.{name}")).unwrap(),
        name,
        name,
        desc::ComponentCategory::Custom("navigation".to_string()),
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires2D,
    );
    descriptor.fields = fields;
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
mod tests {
    use super::*;

    #[test]
    fn obstacle_2d_descriptor_uses_navigation2d_shape_namespace() {
        let mut registry = NodeComponentRegistry::new();
        register_nav_mesh_obstacle_2d_descriptor(&mut registry);
        let descriptor = registry
            .get_by_name("NavMeshObstacle2D")
            .expect("NavMeshObstacle2D descriptor")
            .component_descriptor
            .fields
            .iter()
            .find(|field| field.name == "shape")
            .expect("shape field");

        let desc::FieldType::Custom { descriptor } = &descriptor.ty else {
            panic!("shape should be a custom descriptor");
        };

        assert_eq!(
            descriptor.key.as_str(),
            "acacia.navigation2d.ObstacleShape2D"
        );
    }
}
