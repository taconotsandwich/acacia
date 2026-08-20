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
