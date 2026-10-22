use std::collections::HashMap;

use acacia_app::App;
use acacia_ecs::Active;
use acacia_render::CameraViewportProviders;

use crate::Camera2D;

pub(crate) fn register(app: &mut App) {
    if app
        .world
        .get_resource::<CameraViewportProviders>()
        .is_none()
    {
        app.add_resource(CameraViewportProviders::new());
    }
    app.world
        .resource_mut::<CameraViewportProviders>()
        .register_viewport_provider(viewports_into);
    app.world
        .resource_mut::<CameraViewportProviders>()
        .register_target_validator(is_target);
}

fn viewports_into(
    world: &acacia_ecs::World,
    viewports: &mut HashMap<acacia_core::Entity, acacia_render::CameraViewport>,
) {
    world.query_each::<(acacia_core::Entity, &Camera2D), Active, ()>(|(entity, camera)| {
        viewports.insert(entity, camera.viewport().sanitized());
    });
}

fn is_target(world: &acacia_ecs::World, target: acacia_core::Entity) -> bool {
    world.get_component::<Camera2D>(target).is_some()
}

#[cfg(test)]
#[path = "tests/camera_viewports/mod.rs"]
mod tests;
