//! NavigationPlugin integration tests: verifies resource installation,
//! component registration, and that the three foundation systems are scheduled
//! without panicking. Set-ordering introspection is not exposed by the
//! schedule, so we verify ordering indirectly by running `app.update()`
//! which exercises the topological sort during phase initialization.

use acacia_app::App;
use acacia_core::ComponentTypeId;
use acacia_navigation::{
    NavMeshAgent, NavMeshObstacle, NavMeshSurface, NavigationConfig, NavigationPlugin,
    NavigationWorld, OffMeshLink, RvoSimulation,
};

fn make_app() -> App {
    let mut app = App::new();
    // Time is required because the foundation systems take `Res<Time>`.
    app.add_resource(acacia_app::Time::new());
    app.add_plugin(NavigationPlugin);
    app
}

#[test]
fn plugin_inserts_navigation_world() {
    let app = make_app();
    assert!(app.world.get_resource::<NavigationWorld>().is_some());
}

#[test]
fn plugin_inserts_rvo_simulation() {
    let app = make_app();
    assert!(app.world.get_resource::<RvoSimulation>().is_some());
}

#[test]
fn plugin_registers_navigation_config_settings() {
    let app = make_app();
    assert!(app.world.get_resource::<NavigationConfig>().is_some());
}

#[test]
fn plugin_registers_components() {
    let app = make_app();
    // Each of the four component types must be registered with the world's
    // component registry under the canonical name expected by the spec.
    for name in [
        "NavMeshSurface",
        "NavMeshAgent",
        "NavMeshObstacle",
        "OffMeshLink",
    ] {
        assert!(
            world_has_component(&app, name),
            "component {name} should be registered"
        );
    }
}

#[test]
fn plugin_registers_components_by_type_id() {
    let app = make_app();
    assert!(app
        .world
        .component_registry()
        .get(ComponentTypeId::of::<NavMeshSurface>())
        .is_some());
    assert!(app
        .world
        .component_registry()
        .get(ComponentTypeId::of::<NavMeshAgent>())
        .is_some());
    assert!(app
        .world
        .component_registry()
        .get(ComponentTypeId::of::<NavMeshObstacle>())
        .is_some());
    assert!(app
        .world
        .component_registry()
        .get(ComponentTypeId::of::<OffMeshLink>())
        .is_some());
}

#[test]
fn plugin_schedules_systems_in_order() {
    // The schedule does not currently expose set introspection. Running the
    // app exercises initialization, topological sort over the configured
    // ordering edges, and the systems themselves. If the ordering edges
    // referenced unknown set names or the systems had conflicting borrows,
    // `update()` would panic; the fact that this test reaches the assertions
    // is itself the verification.
    let mut app = make_app();
    app.update();
    assert!(app.world.get_resource::<NavigationWorld>().is_some());
    assert!(app.world.get_resource::<RvoSimulation>().is_some());
}

fn world_has_component(app: &App, name: &str) -> bool {
    app.world
        .component_registry()
        .iter()
        .any(|info| info.name == name)
}
