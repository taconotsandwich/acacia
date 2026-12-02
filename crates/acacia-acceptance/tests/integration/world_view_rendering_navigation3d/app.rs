use acacia_gizmos::{GizmoRenderFrame, Gizmos3D};
use acacia_navigation::debug::{NavDebugConfig, NavDebugDrawBuffer};
use acacia_navigation3d::NavigationWorld3D;
use acacia_node::NodeComponentRegistry;
use acacia_rendering_editor::viewport_world::app::build_editor_viewport_app;

#[test]
fn viewport_app_installs_navigation_overlay_resources() {
    crate::initialize_editor_registry();
    let app = build_editor_viewport_app();

    assert!(app.world.get_resource::<NavigationWorld3D>().is_some());
    assert!(app.world.get_resource::<NavDebugConfig>().is_some());
    assert!(app.world.get_resource::<NavDebugDrawBuffer>().is_some());
    assert!(app.world.get_resource::<Gizmos3D>().is_some());
    assert!(app.world.get_resource::<GizmoRenderFrame>().is_some());
    let registry = app.world.resource::<NodeComponentRegistry>();
    assert!(registry.get_by_name("NavMeshSurface3D").is_some());
    assert!(registry.get_by_name("NavMeshAgent3D").is_some());
}
