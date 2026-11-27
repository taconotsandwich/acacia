//! NavigationPlugin3D integration tests: verifies resource installation,
//! component registration, and that the three foundation systems are scheduled
//! without panicking. Set-ordering introspection is not exposed by the
//! schedule, so we verify ordering indirectly by running `app.update()`
//! which exercises the topological sort during phase initialization.

use acacia_app::App;
use acacia_core::ComponentTypeId;
use acacia_navigation::config::NavigationConfig;
use acacia_navigation3d::config::NavigationConfig3D;
use acacia_navigation3d::{Avoidance3D, NavigationWorld3D, OffMeshLink, OffMeshLinkTraversal};
use acacia_navigation3d::{
    NavMeshAgent3D, NavMeshObstacle3D, NavMeshSurface3D, NavigationPlugin3D,
};
use acacia_node::{NodeComponentRegistry, NodePlugin};

fn make_app() -> App {
    let mut app = App::new();
    // Time is required because the foundation systems take `Res<Time>`.
    app.add_resource(acacia_app::Time::new());
    app.add_plugin(NavigationPlugin3D);
    app
}

#[test]
fn plugin_inserts_navigation_world() {
    let app = make_app();
    assert!(app.world.get_resource::<NavigationWorld3D>().is_some());
}

#[test]
fn plugin_inserts_rvo_simulation() {
    let app = make_app();
    assert!(app.world.get_resource::<Avoidance3D>().is_some());
}

#[test]
fn plugin_registers_navigation_config_settings() {
    let app = make_app();
    assert!(app.world.get_resource::<NavigationConfig>().is_some());
    assert!(app.world.get_resource::<NavigationConfig3D>().is_some());
}

#[test]
fn plugin_registers_components() {
    let app = make_app();
    // Each of the four component types must be registered with the world's
    // component registry under the canonical name expected by the spec.
    for name in [
        "NavMeshSurface3D",
        "NavMeshAgent3D",
        "NavMeshObstacle3D",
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
    assert!(
        app.world
            .component_registry()
            .get(ComponentTypeId::of::<NavMeshSurface3D>())
            .is_some()
    );
    assert!(
        app.world
            .component_registry()
            .get(ComponentTypeId::of::<NavMeshAgent3D>())
            .is_some()
    );
    assert!(
        app.world
            .component_registry()
            .get(ComponentTypeId::of::<NavMeshObstacle3D>())
            .is_some()
    );
    assert!(
        app.world
            .component_registry()
            .get(ComponentTypeId::of::<OffMeshLink>())
            .is_some()
    );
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
    assert!(app.world.get_resource::<NavigationWorld3D>().is_some());
    assert!(app.world.get_resource::<Avoidance3D>().is_some());
}

fn world_has_component(app: &App, name: &str) -> bool {
    app.world
        .component_registry()
        .iter()
        .any(|info| info.name == name)
}

#[test]
fn plugin_registers_off_mesh_link_event() {
    let mut app = make_app();
    // Sending an unregistered event panics with "not registered"; if the
    // event is registered the send succeeds and we can read it back after
    // a swap.
    app.world.send_event(OffMeshLinkTraversal {
        entity: acacia_core::Entity::new(1, 1),
        link_start: glam::Vec3::ZERO,
        link_end: glam::Vec3::ZERO,
        tag: String::new(),
        bidirectional: false,
    });
    app.world.swap_events();
    let read = app.world.read_events::<OffMeshLinkTraversal>();
    assert!(read.is_some());
    assert_eq!(read.unwrap().len(), 1);
}

#[test]
fn plugin_registers_navigation_node_descriptors() {
    // NavigationPlugin3D must register descriptors with the NodeComponentRegistry
    // when it is available. The order NodePlugin -> NavigationPlugin3D and the
    // reverse must both work (the plugin lazily creates the registry).
    let mut app = App::new();
    app.add_resource(acacia_app::Time::new());
    app.add_plugin(NodePlugin);
    app.add_plugin(NavigationPlugin3D);
    let registry = app.world.resource::<NodeComponentRegistry>();
    for name in [
        "NavMeshSurface3D",
        "NavMeshAgent3D",
        "NavMeshObstacle3D",
        "OffMeshLink",
    ] {
        assert!(
            registry.get_by_name(name).is_some(),
            "node component {name} should be registered"
        );
    }
}

#[test]
fn navigation_plugin_lazily_creates_node_registry() {
    // Adding NavigationPlugin3D without NodePlugin must still register
    // descriptors (NavigationPlugin3D creates the registry on demand, mirroring
    // the physics-plugin convention).
    let mut app = App::new();
    app.add_resource(acacia_app::Time::new());
    app.add_plugin(NavigationPlugin3D);
    let registry = app
        .world
        .get_resource::<NodeComponentRegistry>()
        .expect("NavigationPlugin3D should create NodeComponentRegistry lazily");
    assert!(registry.get_by_name("NavMeshAgent3D").is_some());
}
