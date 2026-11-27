use acacia_ecs::World;
use acacia_environment::{VolumetricFog, register_fog_descriptor};

#[test]
fn fog_scene_loading_validates_the_medium() {
    let authored = VolumetricFog {
        anisotropy: -0.7,
        density: 0.08,
        ..Default::default()
    };
    let mut registry = acacia_node::NodeComponentRegistry::new();
    register_fog_descriptor(&mut registry);
    let descriptor = registry.get_by_name("VolumetricFog").unwrap();
    let mut world = World::new();
    world.register_component::<VolumetricFog>("VolumetricFog");
    let entity = world.spawn();
    let data = acacia_binary::to_value(authored).unwrap();
    (descriptor.deserialize_fn)(&mut world, entity, &data).unwrap();
    assert_eq!(
        *world.get_component::<VolumetricFog>(entity).unwrap(),
        authored
    );
    for json in [
        r#"{"density":-1}"#,
        r#"{"anisotropy":1}"#,
        r#"{"absorption":-0.01}"#,
    ] {
        assert!(serde_json::from_str::<VolumetricFog>(json).is_err());
    }
    assert_eq!(
        serde_json::from_str::<VolumetricFog>("{}").unwrap(),
        VolumetricFog::default()
    );
}
