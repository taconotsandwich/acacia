use acacia_app::App;
use acacia_core::ComponentTypeId;
use acacia_navigation_core::{NavDebugConfig, NavigationWorld, RvoSimulation};
use acacia_navigation2d::{
    NavMeshAgent2D, NavMeshObstacle2D, NavMeshSurface2D, NavigationPlugin2D,
};
use acacia_navigation3d::NavigationPlugin3D;
use acacia_node::NodeComponentRegistry;

fn make_app() -> App {
    let mut app = App::new();
    app.add_resource(acacia_app::Time::new());
    app.add_plugin(NavigationPlugin2D);
    app
}

#[test]
fn plugin_registers_2d_components_and_descriptors() {
    let app = make_app();

    for name in ["NavMeshSurface2D", "NavMeshAgent2D", "NavMeshObstacle2D"] {
        assert!(
            app.world
                .component_registry()
                .iter()
                .any(|info| info.name == name),
            "component {name} should be registered"
        );
        assert!(
            app.world
                .resource::<NodeComponentRegistry>()
                .get_by_name(name)
                .is_some(),
            "node component {name} should be registered"
        );
    }

    assert!(
        app.world
            .component_registry()
            .get(ComponentTypeId::of::<NavMeshSurface2D>())
            .is_some()
    );
    assert!(
        app.world
            .component_registry()
            .get(ComponentTypeId::of::<NavMeshAgent2D>())
            .is_some()
    );
    assert!(
        app.world
            .component_registry()
            .get(ComponentTypeId::of::<NavMeshObstacle2D>())
            .is_some()
    );
}

#[test]
fn plugin_installs_and_runs_the_shared_runtime() {
    let mut app = make_app();

    assert!(app.world.get_resource::<NavigationWorld>().is_some());
    assert!(app.world.get_resource::<RvoSimulation>().is_some());
    app.update();
}

#[test]
fn adding_both_dimension_plugins_preserves_shared_resources() {
    let mut app = make_app();
    app.world.resource_mut::<NavDebugConfig>().enabled = false;

    app.add_plugin(NavigationPlugin3D);

    assert!(!app.world.resource::<NavDebugConfig>().enabled);
    app.update();
}
