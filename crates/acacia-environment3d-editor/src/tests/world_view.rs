use acacia_node::NodeComponentRegistry;
use acacia_rendering_editor::viewport_world::build_editor_viewport_app_with_gpu;
// The 3D renderer's editor registers the 3D plugins the environment draws
// through.
use acacia_rendering3d_editor as _;

#[test]
fn the_world_view_hydrates_what_the_environment_authors() {
    crate::initialize_editor_registry();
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
