//! Node-file descriptors for navigation components. Each descriptor knows
//! how to serialize a component's *configuration* fields into the
//! `.acacianode` TOML format -- runtime fields such as `velocity`,
//! `waypoint_index`, `path`, and `on_off_mesh_link` are skipped via
//! `#[serde(skip)]` on the component definitions and therefore are not
//! reflected in the descriptors.

use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;

use crate::components::{
    NavMeshAgent2D, NavMeshAgent3D, NavMeshAreaModifier, NavMeshObstacle2D, NavMeshObstacle3D,
    NavMeshSurface2D, NavMeshSurface3D,
};
use crate::off_mesh_link::OffMeshLink;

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

pub fn register_nav_mesh_surface_3d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<NavMeshSurface3D>(
        "NavMeshSurface3D",
        navigation_descriptor(
            "NavMeshSurface3D",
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

pub fn register_nav_mesh_surface_2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<NavMeshSurface2D>(
        "NavMeshSurface2D",
        navigation_descriptor_for_dimension(
            "NavMeshSurface2D",
            "NavMeshSurface2D",
            desc::ComponentDimension::Requires2D,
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

pub fn register_nav_mesh_agent_3d_descriptor(registry: &mut NodeComponentRegistry) {
    // Inspector ranges follow Unity's default NavMeshAgent3D inspector. The
    // editor (when wired up) reads these via the `FieldAttribute { name:
    // "Range", arguments: {min, max} }` shape used by the rest of the
    // codebase.
    registry.register_with_default_component_descriptor::<NavMeshAgent3D>(
        "NavMeshAgent3D",
        navigation_descriptor(
            "NavMeshAgent3D",
            "Nav Mesh Agent",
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

pub fn register_nav_mesh_agent_2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<NavMeshAgent2D>(
        "NavMeshAgent2D",
        navigation_descriptor_for_dimension(
            "NavMeshAgent2D",
            "NavMeshAgent2D",
            desc::ComponentDimension::Requires2D,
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

pub fn register_nav_mesh_obstacle_3d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<NavMeshObstacle3D>(
        "NavMeshObstacle3D",
        navigation_descriptor(
            "NavMeshObstacle3D",
            "Nav Mesh Obstacle",
            vec![
                field(
                    "shape",
                    "Shape",
                    desc::FieldType::Custom {
                        descriptor: desc::DescriptorRef::new(
                            desc::DescriptorKey::new("acacia.navigation3d.ObstacleShape3D")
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

pub fn register_nav_mesh_obstacle_2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<NavMeshObstacle2D>(
        "NavMeshObstacle2D",
        navigation_descriptor_for_dimension(
            "NavMeshObstacle2D",
            "NavMeshObstacle2D",
            desc::ComponentDimension::Requires2D,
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

pub fn register_nav_mesh_area_modifier_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<NavMeshAreaModifier>(
        "NavMeshAreaModifier",
        navigation_descriptor(
            "NavMeshAreaModifier",
            "Nav Mesh Area Modifier",
            vec![
                field_with_range!("area", "Area", desc::FieldType::U32, 0.0, 63.0),
                field(
                    "shape",
                    "Shape",
                    desc::FieldType::Custom {
                        descriptor: desc::DescriptorRef::new(
                            desc::DescriptorKey::new("acacia.navigation3d.AreaModifierShape")
                                .unwrap(),
                        ),
                    },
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
                field_with_range!("width", "Width", desc::FieldType::F32, 0.0, 5.0),
                field("tag", "Tag", desc::FieldType::String),
            ],
        ),
    );
}

fn navigation_descriptor(
    name: &'static str,
    _display_name: &'static str,
    fields: Vec<desc::FieldDescriptor>,
) -> desc::ComponentDescriptor {
    navigation_descriptor_for_dimension(
        name,
        _display_name,
        desc::ComponentDimension::Requires3D,
        fields,
    )
}

fn navigation_descriptor_for_dimension(
    name: &'static str,
    _display_name: &'static str,
    dimension: desc::ComponentDimension,
    fields: Vec<desc::FieldDescriptor>,
) -> desc::ComponentDescriptor {
    let package = match dimension {
        desc::ComponentDimension::Requires2D => "acacia.navigation2d",
        desc::ComponentDimension::Requires3D => "acacia.navigation3d",
        desc::ComponentDimension::Any => "acacia.navigation",
    };
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new(format!("{package}.{name}")).unwrap(),
        name,
        _display_name,
        desc::ComponentCategory::Custom("navigation".to_string()),
        desc::ComponentClassification::authoring(),
        dimension,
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

    #[test]
    fn obstacle_3d_descriptor_uses_terminal_dimension_shape_key() {
        let mut registry = NodeComponentRegistry::new();
        register_nav_mesh_obstacle_3d_descriptor(&mut registry);
        let descriptor = registry
            .get_by_name("NavMeshObstacle3D")
            .expect("NavMeshObstacle3D descriptor")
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
            "acacia.navigation3d.ObstacleShape3D"
        );
    }

    #[test]
    fn navigation_descriptors_use_dimension_owned_package_keys() {
        let mut registry = NodeComponentRegistry::new();
        register_nav_mesh_agent_3d_descriptor(&mut registry);
        register_nav_mesh_surface_3d_descriptor(&mut registry);
        register_nav_mesh_obstacle_3d_descriptor(&mut registry);
        register_nav_mesh_agent_2d_descriptor(&mut registry);
        register_nav_mesh_surface_2d_descriptor(&mut registry);
        register_nav_mesh_obstacle_2d_descriptor(&mut registry);

        for key in [
            "acacia.navigation3d.NavMeshAgent3D",
            "acacia.navigation3d.NavMeshSurface3D",
            "acacia.navigation3d.NavMeshObstacle3D",
            "acacia.navigation2d.NavMeshAgent2D",
            "acacia.navigation2d.NavMeshSurface2D",
            "acacia.navigation2d.NavMeshObstacle2D",
        ] {
            let key = desc::DescriptorKey::new(key).unwrap();
            assert!(registry.get_by_descriptor_key(&key).is_some());
        }
    }
}
