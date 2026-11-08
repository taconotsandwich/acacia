use acacia_core::{AssetId, ComponentTypeId, Entity};
use acacia_ecs::{GlobalTransform2D, LocalTransform2D, World, WorldAccess};
use acacia_render::Renderer2DId;
use acacia_render2d::{Camera2D, PixelsPerUnit, ScreenSize};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::camera_2d::{
    CameraProjectionError2D, install_camera2d_access_adapter, install_camera2d_fit_zoom_adapter,
    install_camera2d_projection_adapters,
};
use acacia_scripting_core::types::{FfiCamera2D, FfiVec2};
use glam::Vec2;

pub(super) fn install_projection_adapters() {
    install_camera2d_access_adapter(camera2d_read, camera2d_write);
    install_camera2d_projection_adapters(camera2d_screen_to_world, camera2d_world_to_screen);
    install_camera2d_fit_zoom_adapter(camera2d_fit_zoom);
}

fn camera2d_read(world: &World, entity: Entity) -> Option<FfiCamera2D> {
    let camera = world.get_component::<Camera2D>(entity)?;
    Some(FfiCamera2D {
        zoom: camera.zoom,
        background_color_r: camera.background_color[0],
        background_color_g: camera.background_color[1],
        background_color_b: camera.background_color[2],
        background_color_a: camera.background_color[3],
        viewport_x: camera.viewport[0],
        viewport_y: camera.viewport[1],
        viewport_width: camera.viewport[2],
        viewport_height: camera.viewport[3],
        target_texture: camera.target_texture,
        culling_mask: camera.culling_mask,
        zone_layers: camera.zone_layers,
        priority: camera.priority,
        clear_mode: camera.clear_mode,
        renderer_id: *camera.renderer.0.uuid().as_bytes(),
    })
}

fn camera2d_write(world: &World, entity: Entity, camera: FfiCamera2D) -> bool {
    let written = WorldAccess::from_shared(world).with_component_mut_by_id(
        entity,
        ComponentTypeId::of::<Camera2D>(),
        |mut slot| {
            let live = slot.typed_mut::<Camera2D>()?;
            *live = Camera2D {
                zoom: camera.zoom,
                background_color: [
                    camera.background_color_r,
                    camera.background_color_g,
                    camera.background_color_b,
                    camera.background_color_a,
                ],
                viewport: [
                    camera.viewport_x,
                    camera.viewport_y,
                    camera.viewport_width,
                    camera.viewport_height,
                ],
                target_texture: camera.target_texture,
                culling_mask: camera.culling_mask,
                zone_layers: camera.zone_layers,
                priority: camera.priority,
                clear_mode: camera.clear_mode,
                renderer: Renderer2DId(AssetId::from_uuid(uuid::Uuid::from_bytes(
                    camera.renderer_id,
                ))),
            };
            Some(())
        },
    );
    written.flatten().is_some()
}

fn camera2d_context(
    world: &World,
    entity: Entity,
) -> Result<(Camera2D, Vec2, ScreenSize, PixelsPerUnit), CameraProjectionError2D> {
    let mut camera = world
        .get_component::<Camera2D>(entity)
        .map(|camera| *camera)
        .ok_or_else(|| {
            CameraProjectionError2D::new(StatusCode::ComponentNotFound, "entity has no Camera2D")
        })?;
    if acacia_scripting_core::script_commands::is_deferred()
        && let Some(pending) = acacia_scripting_core::script_commands::overlay_get_camera_2d(entity)
    {
        camera.zoom = pending.zoom;
        camera.viewport = [
            pending.viewport_x,
            pending.viewport_y,
            pending.viewport_width,
            pending.viewport_height,
        ];
    }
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

fn camera2d_fit_zoom(
    world: &World,
    entity: Entity,
    world_size: FfiVec2,
) -> Result<f32, CameraProjectionError2D> {
    let (camera, _, screen, ppu) = camera2d_context(world, entity)?;
    camera.fit_zoom(Vec2::new(world_size.x, world_size.y), &screen, &ppu)
        .ok_or_else(|| CameraProjectionError2D::new(
            StatusCode::InvalidArgument,
            "Camera2D fitting requires positive finite world extents, pixel density and screen size",
        ))
}

#[cfg(test)]
#[path = "../tests/plugin/camera2d.rs"]
mod tests;
