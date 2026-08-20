use acacia_core::Entity;
use acacia_ecs::{GlobalTransform2D, LocalTransform2D, World};
use acacia_render2d::{Camera2D, PixelsPerUnit, ScreenSize};
use acacia_scripting_core::ffi::camera_2d::{
    install_camera2d_projection_adapters, CameraProjectionError2D,
};
use acacia_scripting_core::types::FfiVec2;
use acacia_scripting_core::StatusCode;
use glam::Vec2;

pub(super) fn install_projection_adapters() {
    install_camera2d_projection_adapters(camera2d_screen_to_world, camera2d_world_to_screen);
}

fn camera2d_context(
    world: &World,
    entity: Entity,
) -> Result<(Camera2D, Vec2, ScreenSize, PixelsPerUnit), CameraProjectionError2D> {
    let camera = world
        .get_component::<Camera2D>(entity)
        .map(|camera| *camera)
        .ok_or_else(|| {
            CameraProjectionError2D::new(StatusCode::ComponentNotFound, "entity has no Camera2D")
        })?;
    let position = world
        .get_component::<GlobalTransform2D>(entity)
        .map(|transform| transform.position)
        .or_else(|| {
            world
                .get_component::<LocalTransform2D>(entity)
                .map(|transform| transform.position)
        })
        .unwrap_or(Vec2::ZERO);
    let screen = world
        .get_resource::<ScreenSize>()
        .map(|screen| *screen)
        .unwrap_or_default();
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();

    Ok((camera, position, screen, ppu))
}

fn camera2d_screen_to_world(
    world: &World,
    entity: Entity,
    screen_point: FfiVec2,
) -> Result<FfiVec2, CameraProjectionError2D> {
    let (camera, position, screen, ppu) = camera2d_context(world, entity)?;
    let result = acacia_render2d::screen_to_world(
        &camera,
        position,
        Vec2::new(screen_point.x, screen_point.y),
        &screen,
        &ppu,
    );
    Ok(FfiVec2 {
        x: result.x,
        y: result.y,
    })
}

fn camera2d_world_to_screen(
    world: &World,
    entity: Entity,
    world_point: FfiVec2,
) -> Result<FfiVec2, CameraProjectionError2D> {
    let (camera, position, screen, ppu) = camera2d_context(world, entity)?;
    let result = acacia_render2d::world_to_screen(
        &camera,
        position,
        Vec2::new(world_point.x, world_point.y),
        &screen,
        &ppu,
    );
    Ok(FfiVec2 {
        x: result.x,
        y: result.y,
    })
}
