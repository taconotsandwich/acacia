use acacia_api_desc as desc;
use acacia_app::App;
use acacia_core::ComponentTypeId;
use acacia_navigation::rvo::RvoSimulation;
use acacia_navigation_core::NavigationWorld;
use acacia_navigation2d::{
    NavMeshAgent2D, NavMeshObstacle2D, NavMeshSurface2D, NavigationPlugin2D,
    register_nav_mesh_obstacle_2d_descriptor,
};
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
fn obstacle_descriptor_keeps_the_navigation2d_shape_key() {
    let mut registry = NodeComponentRegistry::new();
    register_nav_mesh_obstacle_2d_descriptor(&mut registry);
    let descriptor = registry
        .get_by_name("NavMeshObstacle2D")
        .expect("NavMeshObstacle2D descriptor");
    assert_eq!(
        descriptor.type_id,
        acacia_core::ComponentTypeId::of::<NavMeshObstacle2D>()
    );
    let shape = descriptor
        .component_descriptor
        .fields
        .iter()
        .find(|field| field.name == "shape")
        .expect("shape field");
    let desc::FieldType::Custom { descriptor } = &shape.ty else {
        panic!("shape should be a custom descriptor");
    };
    assert_eq!(
        descriptor.key.as_str(),
        "acacia.navigation2d.ObstacleShape2D"
    );
}
