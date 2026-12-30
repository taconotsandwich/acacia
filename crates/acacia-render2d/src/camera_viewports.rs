use std::collections::HashMap;

use acacia_app::App;
use acacia_ecs::Active;
use acacia_render::CameraViewportProviders;

use crate::Camera2D;

pub(crate) fn register(app: &mut App) {
    if app.world.get_resource::<CameraViewportProviders>().is_none() {
        app.add_resource(CameraViewportProviders::new());
    }
    let mut providers = app.world.resource_mut::<CameraViewportProviders>();
    providers.register_viewport_provider(viewports_into);
    providers.register_target_validator(is_target);
    providers.register_window_main_camera_provider(
        acacia_render::CameraSourceKind::Camera2D,
        crate::camera_selection::window_main_camera_2d,
    );
}

fn viewports_into(
    world: &acacia_ecs::World,
    viewports: &mut HashMap<acacia_core::Entity, acacia_render::CameraViewport>,
) {
    let ppu = world
        .get_resource::<crate::PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    world.query_each::<(acacia_core::Entity, &Camera2D), Active, ()>(|(entity, camera)| {
        if !acacia_render::render_texture_asset::resolve_camera_target(world, camera.target_texture()).is_ready() {
            return;
        }
        let viewport = if camera.scaling_mode() == crate::PixelScalingMode::Free {
            camera.viewport().sanitized()
        } else {
            let target_size = crate::camera_2d_target_size(world, camera);
            if target_size.width() == 0 || target_size.height() == 0 {
                camera.viewport().sanitized()
            } else {
                crate::camera2d::resolve_camera_2d_projection(camera, glam::Vec2::ZERO, &target_size, &ppu)
                    .active_viewport
            }
        };
        viewports.insert(entity, viewport);
    });
}

fn is_target(world: &acacia_ecs::World, target: acacia_core::Entity) -> bool {
    world.get_component::<Camera2D>(target).is_some()
}

#[cfg(test)]
#[path = "tests/camera_viewports/mod.rs"]
mod tests;
