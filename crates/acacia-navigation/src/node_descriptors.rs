//! Compatibility exports for dimension-owned navigation descriptors.

pub use acacia_navigation2d::{
    register_nav_mesh_agent_2d_descriptor, register_nav_mesh_obstacle_2d_descriptor,
    register_nav_mesh_surface_2d_descriptor,
};
pub use acacia_navigation3d::{
    register_nav_mesh_agent_3d_descriptor, register_nav_mesh_area_modifier_descriptor,
    register_nav_mesh_obstacle_3d_descriptor, register_nav_mesh_surface_3d_descriptor,
    register_off_mesh_link_descriptor,
};

#[cfg(test)]
mod tests {
    use acacia_api_desc as desc;
    use acacia_node::NodeComponentRegistry;

    use super::*;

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
