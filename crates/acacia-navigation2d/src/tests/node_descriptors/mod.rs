use super::*;

#[test]
fn surface_outline_is_a_vec2_array_and_roundtrips_through_the_component() {
    let mut registry = NodeComponentRegistry::new();
    register_nav_mesh_surface_2d_descriptor(&mut registry);
    let descriptor = registry.get_by_name("NavMeshSurface2D").unwrap();
    let outline = descriptor
        .component_descriptor
        .fields
        .iter()
        .find(|field| field.name == "outline")
        .unwrap();
    assert!(
        matches!(&outline.ty, desc::FieldType::Array { element } if matches!(**element, desc::FieldType::Vec2))
    );
    let surface = NavMeshSurface2D {
        outline: vec![glam::Vec2::ZERO, glam::Vec2::X, glam::Vec2::Y],
        ..Default::default()
    };
    let value = acacia_binary::to_value(&surface).unwrap();
    assert_eq!(
        acacia_binary::from_value::<NavMeshSurface2D>(value).unwrap(),
        surface
    );
}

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
