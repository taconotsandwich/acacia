use super::*;

#[test]
fn settings_defaults_and_overrides_roundtrip() {
    let config = NavigationConfig2D::default();
    assert!(config.auto_bake);
    assert_eq!(config.obstacle_layers, u32::MAX);
    assert_eq!(config.bake.max_verts_per_poly, 6);
    assert_eq!(
        NavigationConfig2D::from_value_table(&Table::new()).unwrap(),
        config
    );
    let config = NavigationConfig2D {
        auto_bake: false,
        obstacle_layers: 3,
        bake: NavMeshBakeSettings2D {
            max_verts_per_poly: 4,
        },
    };
    assert_eq!(
        NavigationConfig2D::from_value_table(&config.to_value_table().unwrap()).unwrap(),
        config
    );
}
