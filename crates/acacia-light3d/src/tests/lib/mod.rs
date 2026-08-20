
use super::*;
use acacia_app::App;
use acacia_node::{NodeComponentRegistry, NodePlugin};

#[test]
fn light3d_plugin_registers_components_and_node_descriptors() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin3D);

    assert!(app
        .world
        .component_registry()
        .iter()
        .any(|info| info.name == "DirectionalLight3D"));
    let registry = app.world.resource::<NodeComponentRegistry>();
    assert!(registry.get_by_name("DirectionalLight3D").is_some());
    assert!(registry.get_by_name("PointLight3D").is_some());
    assert!(registry.get_by_name("SpotLight3D").is_some());
}
