use acacia_ecs::World;
use acacia_node::NodeComponentRegistry;

use crate::{GizmoRenderer2D, GizmoRenderer3D};

/// Register the components that draw a retained gizmo with `world` and, when
/// it loads nodes, their descriptors.
pub(crate) fn register_gizmo_renderers(world: &mut World) {
    world.register_component::<GizmoRenderer2D>("GizmoRenderer2D");
    world.register_component::<GizmoRenderer3D>("GizmoRenderer3D");
    if let Some(mut registry) = world.get_resource_mut::<NodeComponentRegistry>() {
        register_gizmo_renderer_descriptors(&mut registry);
    }
}

/// Register the node descriptors of [`GizmoRenderer2D`] and
/// [`GizmoRenderer3D`], once.
pub fn register_gizmo_renderer_descriptors(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("GizmoRenderer2D").is_none() {
        registry.register_custom(GizmoRenderer2D::node_component_registration());
    }
    if registry.get_by_name("GizmoRenderer3D").is_none() {
        registry.register_custom(GizmoRenderer3D::node_component_registration());
    }
}
