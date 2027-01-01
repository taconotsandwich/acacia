use acacia_core::engine::ToGlam;
use acacia_ecs::world::World;
use acacia_render2d::{Camera2D, Render2DSettings, ScreenSize, active_camera_2d_with_transform, build_view_projection};
use glam::{Vec2, Vec3};

use super::{CpuParticleSystem2D, GpuParticleSystem2D};
use acacia_vfx::engine::component_kit::{VfxViewCamera, VfxViewDescriptor, VfxViewUniform, register_vfx_view};

pub(crate) fn register(world: &mut World) {
    register_vfx_view::<CpuParticleSystem2D, GpuParticleSystem2D>(
        world,
        VfxViewDescriptor {
            camera: |world| VfxViewCamera {
                position: camera_position(world).unwrap_or(Vec3::ZERO),
                facing: Vec3::Z,
                mask: camera_mask(world),
                depth_view_projection: None,
            },
            uniform: output_view_uniform,
            output_rect: |world, native, width, height| {
                let camera = active_camera(world).map_or(native, |(camera, _)| {
                    acacia_render::engine::viewport_pixel_rect(camera.viewport(), width, height)
                });
                acacia_render::camera_pass_rect(camera, (native.x, native.y, native.width, native.height), None)
            },
            emitter_position: |world, entity| {
                world
                    .get_component::<acacia_ecs::WorldTransform2D>(entity)
                    .map_or(Vec3::ZERO, |transform| transform.position().to_glam().extend(0.0))
            },
            prepare_draw_order: |world| {
                if let Some(camera) = camera_position(world) {
                    let mask = camera_mask(world);
                    acacia_vfx::engine::component_kit::prepare_particle_draw_order(
                        world,
                        acacia_vfx::ParticleDimension::D2,
                        camera,
                        mask,
                    );
                }
            },
        },
    );
}

pub(crate) fn camera_mask(world: &World) -> u32 {
    active_camera(world)
        .map(|(camera, _)| camera.culling_mask().value())
        .or_else(|| world.get_resource::<acacia_render::CurrentRenderCamera>().map(|_| 0))
        .unwrap_or(u32::MAX)
}

fn active_camera_with_entity(world: &World) -> Option<(acacia_core::Entity, Camera2D, Vec2)> {
    if world.get_resource::<acacia_render::CurrentRenderCamera>().is_some() {
        return match acacia_render2d::render_2d_view(world) {
            Some(acacia_render2d::Render2DView::Camera2D(camera)) => {
                Some((camera.entity, camera.camera, camera.transform.position().to_glam()))
            }
            _ => None,
        };
    }
    active_camera_2d_with_transform(world)
        .map(|(entity, camera, transform)| (entity, camera, transform.position().to_glam()))
}

fn active_camera(world: &World) -> Option<(Camera2D, Vec2)> {
    active_camera_with_entity(world).map(|(_, camera, position)| (camera, position))
}

pub(crate) fn camera_position(world: &World) -> Option<Vec3> {
    active_camera(world).map(|(_, position)| position.extend(0.0))
}

fn output_view_uniform(world: &World) -> Option<VfxViewUniform> {
    let (entity, camera, position) = active_camera_with_entity(world)?;
    if let Some(view) = world.get_resource::<acacia_render::CurrentRenderView>()
        && view.space == acacia_render::RenderViewSpace::World2D
        && view.entity == Some(entity)
    {
        return Some(VfxViewUniform {
            view_projection: view.unjittered_view_projection.to_cols_array_2d(),
            camera_right: [1.0, 0.0, 0.0, 0.0],
            camera_up: [0.0, 1.0, 0.0, 0.0],
            params: [0.0; 4],
        });
    }
    let screen = acacia_render2d::camera_2d_target_size(world, &camera);
    let settings = Render2DSettings::from_world(world);
    Some(build_view_uniform_2d(&camera, position, &screen, &settings))
}

fn build_view_uniform_2d(
    camera: &Camera2D,
    camera_pos: Vec2,
    screen: &ScreenSize,
    settings: &Render2DSettings,
) -> VfxViewUniform {
    let vp = build_view_projection(camera, camera_pos, screen, settings);
    VfxViewUniform {
        view_projection: vp.to_cols_array_2d(),
        camera_right: [1.0, 0.0, 0.0, 0.0],
        camera_up: [0.0, 1.0, 0.0, 0.0],
        params: [0.0; 4],
    }
}
