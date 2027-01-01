use acacia_core::engine::ToGlam;
use acacia_ecs::{WorldTransform3D, world::World};
use acacia_render3d::{Camera3D, main_camera_3d};
use glam::Vec3;

use crate::{CpuParticleSystem3D, GpuParticleSystem3D};
use acacia_vfx::engine::component_kit::{VfxViewCamera, VfxViewDescriptor, VfxViewUniform, register_vfx_view};

pub(crate) fn register(world: &mut World) {
    register_vfx_view::<CpuParticleSystem3D, GpuParticleSystem3D>(
        world,
        VfxViewDescriptor {
            camera,
            uniform: |world| {
                main_camera_3d(world).map(|(_, camera, transform)| build_view_uniform(&camera, &transform))
            },
            output_rect: |_, native, _, _| Some(native),
            emitter_position: |world, entity| {
                world
                    .get_component::<WorldTransform3D>(entity)
                    .map_or(Vec3::ZERO, |transform| transform.position().to_glam())
            },
            prepare_draw_order: |_| {},
        },
    );
}

pub(crate) fn camera_mask(world: &World) -> u32 {
    main_camera_3d(world).map_or(u32::MAX, |(_, camera, _)| camera.culling_mask().value())
}

fn camera(world: &World) -> VfxViewCamera {
    let mask = if world
        .get_resource::<acacia_render::CurrentRenderCamera>()
        .is_some_and(|camera| camera.kind == Some(acacia_render::CameraSourceKind::Camera2D))
    {
        0
    } else {
        camera_mask(world)
    };
    main_camera_3d(world).map_or(
        VfxViewCamera {
            position: Vec3::ZERO,
            facing: Vec3::Z,
            mask,
            depth_view_projection: None,
        },
        |(_, camera, transform)| VfxViewCamera {
            position: transform.position().to_glam(),
            facing: (transform.rotation().to_glam() * Vec3::Z).normalize_or_zero(),
            mask,
            depth_view_projection: Some((camera.view_matrix(&transform) * camera.projection_matrix()).to_glam()),
        },
    )
}

pub(crate) fn build_view_uniform(camera: &Camera3D, transform: &WorldTransform3D) -> VfxViewUniform {
    let vp = (camera.view_matrix(transform) * camera.projection_matrix()).to_glam();
    let right = (transform.rotation().to_glam() * Vec3::X).normalize_or_zero();
    let up = (transform.rotation().to_glam() * Vec3::Y).normalize_or_zero();
    VfxViewUniform {
        view_projection: vp.to_cols_array_2d(),
        camera_right: [right.x, right.y, right.z, 0.0],
        camera_up: [up.x, up.y, up.z, 0.0],
        params: [0.0; 4],
    }
}

#[cfg(test)]
#[path = "tests/view/mod.rs"]
mod tests;
