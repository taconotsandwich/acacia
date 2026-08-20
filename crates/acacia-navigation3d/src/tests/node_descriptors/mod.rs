use super::*;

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
