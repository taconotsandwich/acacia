use super::*;
use acacia_core::ComponentTypeId;
use acacia_node::NodeComponentRegistry;

#[test]
fn plugin_registers_tilemap_component() {
    let mut app = App::new();
    app.add_plugin(TilemapPlugin);
    // World must know about the Tilemap2D component type after the plugin
    // runs — `register_component` is idempotent and recording it in the
    // type registry is the contract every component plugin satisfies.
    let registry = app.world.component_registry();
    assert!(registry.get(ComponentTypeId::of::<Tilemap2D>()).is_some());
    assert!(
        registry
            .get(ComponentTypeId::of::<TilemapAnimator>())
            .is_some()
    );
}

#[test]
fn plugin_creates_asset_server_when_missing() {
    let mut app = App::new();
    app.add_plugin(TilemapPlugin);
    // AssetServer must be present after install; loader registration
    // itself is exercised by per-loader tests in their own modules.
    assert!(app.world.get_resource::<AssetServer>().is_some());
}

#[test]
fn plugin_registers_node_descriptor_when_registry_present() {
    let mut app = App::new();
    app.add_resource(NodeComponentRegistry::new());
    app.add_plugin(TilemapPlugin);
    let registry = app.world.get_resource::<NodeComponentRegistry>().unwrap();
    assert!(registry.get_by_name("Tilemap2D").is_some());
    assert!(registry.get_by_name("TilemapAnimator").is_some());
}

#[test]
fn plugin_does_not_require_node_registry() {
    // Without NodeComponentRegistry the plugin must still install
    // cleanly — headless tests rely on this no-op path.
    let mut app = App::new();
    app.add_plugin(TilemapPlugin);
    assert!(app.world.get_resource::<NodeComponentRegistry>().is_none());
}
