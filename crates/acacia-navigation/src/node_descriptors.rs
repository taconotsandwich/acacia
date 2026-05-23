//! Node-file descriptors for navigation components. Each descriptor knows
//! how to serialize a component's *configuration* fields into the
//! `.acacianode` TOML format -- runtime fields such as `velocity`,
//! `waypoint_index`, `path`, and `on_off_mesh_link` are skipped via
//! `#[serde(skip)]` on the component definitions and therefore are not
//! reflected in the descriptors.

use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;

use crate::components::{NavMeshAgent, NavMeshObstacle, NavMeshSurface};
use crate::off_mesh_link::OffMeshLink;

pub fn register_nav_mesh_surface_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<NavMeshSurface>(
        "NavMeshSurface",
        navigation_descriptor(
            "NavMeshSurface",
            "Nav Mesh Surface",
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

pub fn register_nav_mesh_agent_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<NavMeshAgent>(
        "NavMeshAgent",
        navigation_descriptor(
            "NavMeshAgent",
            "Nav Mesh Agent",
            vec![
                field("agent_type_id", "Agent Type ID", desc::FieldType::U32),
                field("speed", "Speed", desc::FieldType::F32),
                field("angular_speed", "Angular Speed", desc::FieldType::F32),
                field("acceleration", "Acceleration", desc::FieldType::F32),
                field(
                    "stopping_distance",
                    "Stopping Distance",
                    desc::FieldType::F32,
                ),
                field(
                    "avoidance_enabled",
                    "Avoidance Enabled",
                    desc::FieldType::Bool,
                ),
                field(
                    "avoidance_priority",
                    "Avoidance Priority",
                    desc::FieldType::U32,
                ),
                field("auto_braking", "Auto Braking", desc::FieldType::Bool),
            ],
        ),
    );
}

pub fn register_nav_mesh_obstacle_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<NavMeshObstacle>(
        "NavMeshObstacle",
        navigation_descriptor(
            "NavMeshObstacle",
            "Nav Mesh Obstacle",
            vec![
                field(
                    "shape",
                    "Shape",
                    desc::FieldType::Custom {
                        descriptor: desc::DescriptorRef::new(
                            desc::DescriptorKey::new("acacia.navigation.ObstacleShape").unwrap(),
                        ),
                    },
                ),
                field("carve", "Carve", desc::FieldType::Bool),
                field(
                    "carve_move_threshold",
                    "Carve Move Threshold",
                    desc::FieldType::F32,
                ),
            ],
        ),
    );
}

pub fn register_off_mesh_link_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<OffMeshLink>(
        "OffMeshLink",
        navigation_descriptor(
            "OffMeshLink",
            "Off Mesh Link",
            vec![
                field("start", "Start", desc::FieldType::Vec3),
                field("end", "End", desc::FieldType::Vec3),
                field("bidirectional", "Bidirectional", desc::FieldType::Bool),
                field("area", "Area", desc::FieldType::U32),
                field("width", "Width", desc::FieldType::F32),
                field("tag", "Tag", desc::FieldType::String),
            ],
        ),
    );
}

fn navigation_descriptor(
    name: &'static str,
    display_name: &'static str,
    fields: Vec<desc::FieldDescriptor>,
) -> desc::ComponentDescriptor {
    let mut descriptor = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new(format!("acacia.navigation.{name}")).unwrap(),
        name,
        display_name,
        desc::ComponentCategory::Custom("navigation".to_string()),
        desc::ComponentClassification::authoring(),
    );
    descriptor.fields = fields;
    descriptor
}

fn field(
    name: &'static str,
    display_name: &'static str,
    ty: desc::FieldType,
) -> desc::FieldDescriptor {
    desc::FieldDescriptor::new(name, display_name, ty)
}
