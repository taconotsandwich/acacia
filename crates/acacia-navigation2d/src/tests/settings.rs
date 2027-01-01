use super::*;

#[test]
fn settings_defaults_and_overrides_roundtrip() {
    let config = NavigationSettings2D::default();
    assert!(config.auto_bake);
    assert_eq!(config.obstacle_layers, PhysicsLayerMask::ALL);
    assert_eq!(config.bake.max_verts_per_poly, 6);
    assert_eq!(NavigationSettings2D::from_value_table(&Table::new()).unwrap(), config);
    let config = NavigationSettings2D {
        auto_bake: false,
        obstacle_layers: PhysicsLayerMask::new(3),
        bake: NavMeshBakeSettings2D { max_verts_per_poly: 4 },
    };
    assert_eq!(
        NavigationSettings2D::from_value_table(&config.to_value_table().unwrap()).unwrap(),
        config
    );
}
