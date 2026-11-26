use acacia_ecs::{GlobalTransform3D, world::World};
use acacia_render3d::{Camera3D, main_camera3d};
use glam::Vec3;

use crate::{CpuParticleSystem3D, GpuParticleSystem3D};
use acacia_vfx::unstable::component_kit::{
    VfxViewCamera, VfxViewDescriptor, VfxViewUniform, register_vfx_view,
};

pub(crate) fn register(world: &mut World) {
    register_vfx_view::<CpuParticleSystem3D, GpuParticleSystem3D>(
        world,
        VfxViewDescriptor {
            camera,
            uniform: |world| {
                main_camera3d(world)
                    .map(|(_, camera, transform)| build_view_uniform(&camera, &transform))
            },
            output_rect: |_, native, _, _| Some(native),
            emitter_position: |world, entity| {
                world
                    .get_component::<GlobalTransform3D>(entity)
                    .map_or(Vec3::ZERO, |transform| transform.position)
            },
            prepare_draw_order: |_| {},
        },
    );
}

pub(crate) fn camera_mask(world: &World) -> u32 {
    main_camera3d(world).map_or(u32::MAX, |(_, camera, _)| camera.culling_mask)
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
    main_camera3d(world).map_or(
        VfxViewCamera {
            position: Vec3::ZERO,
            facing: Vec3::Z,
            mask,
            depth_view_projection: None,
        },
        |(_, camera, transform)| VfxViewCamera {
            position: transform.position,
            facing: (transform.rotation * Vec3::Z).normalize_or_zero(),
            mask,
            depth_view_projection: Some(
                camera.projection_matrix() * camera.view_matrix(&transform),
            ),
        },
    )
}

pub(crate) fn build_view_uniform(
    camera: &Camera3D,
    transform: &GlobalTransform3D,
) -> VfxViewUniform {
    let vp = camera.projection_matrix() * camera.view_matrix(transform);
    let right = (transform.rotation * Vec3::X).normalize_or_zero();
    let up = (transform.rotation * Vec3::Y).normalize_or_zero();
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
