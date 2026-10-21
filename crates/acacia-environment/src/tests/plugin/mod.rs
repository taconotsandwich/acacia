use super::*;
use acacia_app::App;
use acacia_core::ComponentTypeId;

#[test]
fn the_plugin_registers_the_atmosphere_component() {
    let mut app = App::new();
    app.add_plugin(EnvironmentPlugin);

    let type_id = ComponentTypeId::of::<Atmosphere>();
    assert!(app.world.component_registry().get(type_id).is_some());
}

#[test]
fn the_plugin_registers_the_atmosphere_descriptor_when_nodes_load() {
    let mut app = App::new();
    app.add_resource(NodeComponentRegistry::new());
    app.add_plugin(EnvironmentPlugin);

    let registry = app.world.resource::<NodeComponentRegistry>();
    assert!(registry.get_by_name("Atmosphere").is_some());
}

#[test]
fn the_plugin_registers_the_sky_cubemap_component_and_descriptor() {
    let mut app = App::new();
    app.add_resource(NodeComponentRegistry::new());
    app.add_plugin(EnvironmentPlugin);

    let type_id = ComponentTypeId::of::<SkyCubemap>();
    assert!(app.world.component_registry().get(type_id).is_some());
    let registry = app.world.resource::<NodeComponentRegistry>();
    assert!(registry.get_by_name("SkyCubemap").is_some());
}
