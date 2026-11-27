use acacia_editor_host::viewport_world::build_editor_viewport_app_with_gpu;
use acacia_node::NodeComponentRegistry;

#[test]
fn the_world_view_hydrates_what_the_environment_authors() {
    let app = build_editor_viewport_app_with_gpu(None);
    let registry = app.world.resource::<NodeComponentRegistry>();
    for component in [
        "Atmosphere",
        "VolumetricFog",
        "SkyCubemap",
        "VolumetricClouds",
    ] {
        assert!(
            registry.get_by_name(component).is_some(),
            "the World View must hydrate {component}"
        );
    }
}
