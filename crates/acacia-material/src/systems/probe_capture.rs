use super::*;
use acacia_ecs::{Resource, World};
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::{
    CurrentRenderCamera, CurrentRenderZones, CurrentViewHistory, RenderPipelineFrame,
};
use acacia_render3d::{CaptureCamera3D, Projection};
use glam::{Mat3, Quat};

fn restore<T: Resource>(world: &mut World, resource: Option<T>) {
    world.remove_resource::<T>();
    if let Some(resource) = resource {
        world.insert_resource(resource);
    }
}

/// Preserve the already prepared default view as well as authored camera jobs.
/// Success and reported capture errors restore through the existing uploads.
pub(crate) fn with_probe_capture_state<R>(
    world: &mut World,
    capture: impl FnOnce(&mut World) -> R,
) -> R {
    let camera = world.remove_resource::<CurrentRenderCamera>();
    let view = world.remove_resource::<CurrentRenderView>();
    let output = world.remove_resource::<CurrentRenderCameraOutput>();
    let zones = world.remove_resource::<CurrentRenderZones>();
    let history = world.remove_resource::<CurrentViewHistory>();
    let snapshot = world.remove_resource::<CaptureCamera3D>();
    let draws = world.remove_resource::<DrawLists>();
    let visibility = world.remove_resource::<VisibilityBitset3D>();
    let uniforms = world
        .get_resource::<CameraUniformBuffer>()
        .and_then(|buffer| buffer.snapshot());
    let cascades = world
        .get_resource::<acacia_light3d::shadow::ShadowState>()
        .map(|state| state.cascades.clone());
    world.insert_resource(DrawLists::default());
    world.insert_resource(VisibilityBitset3D::default());

    let result = capture(world);

    restore(world, snapshot);
    restore(world, camera);
    restore(world, view);
    restore(world, output);
    restore(world, zones);
    restore(world, history);
    restore(world, draws);
    restore(world, visibility);
    if let Some(uniforms) = uniforms {
        queue_camera_uniforms(world, &uniforms);
    }
    finalize_camera_draws(world);
    if let Some(cascades) = cascades {
        crate::shadow_feature::restore_cascades(world, cascades);
    }
    result
}

pub(crate) fn render_probe_face(
    world: &mut World,
    frame: &mut RenderPipelineFrame<'_>,
    entity: Entity,
    position: Vec3,
    culling_mask: u32,
    face: u32,
    target: u64,
) -> bool {
    let (direction, up) = face_axes(face);
    let transform = GlobalTransform3D {
        position,
        rotation: Quat::from_mat3(&Mat3::from_cols(up.cross(direction), up, direction)),
        scale: Vec3::ONE,
    };
    let camera = Camera3D {
        projection: Projection::Perspective {
            fov_y: std::f32::consts::FRAC_PI_2,
            aspect: 1.0,
            near: 0.05,
            far: 1000.0,
        },
        culling_mask,
        target_texture: target,
        ..Default::default()
    };
    let settings = ActiveCameraSettings {
        viewport: CameraViewport::FULL,
        clear_mode: CameraClearMode::Sky,
        color_clear: Some(acacia_gpu::api::Color::BLACK),
        clear_depth: true,
        draws_sky: true,
        environment_effects: acacia_render::EnvironmentEffects::ALL,
        pre_exposure: 1.0,
        target_texture: Some(target),
        renderer: None,
        culling_mask,
    };
    let job = CameraRenderJob {
        entity,
        camera,
        transform,
        settings,
        is_main: false,
    };
    let view =
        acacia_render3d::current_render_view_from_camera3d(entity, &job.camera, &job.transform);
    let mut output = job.render_output(Some(view));
    output.capture = true;
    output.zone_point = Some(acacia_render::ZonePoint::Point3D(position));
    output.zone_layers = u32::MAX;
    world.insert_resource(CaptureCamera3D {
        entity,
        camera: job.camera.clone(),
        transform: job.transform,
    });
    prepare_camera_render_job(world, &job);
    let succeeded = frame.render_output(world, output);
    world.remove_resource::<CaptureCamera3D>();
    succeeded
}

fn face_axes(face: u32) -> (Vec3, Vec3) {
    match face {
        0 => (Vec3::X, Vec3::Y),
        1 => (Vec3::NEG_X, Vec3::Y),
        2 => (Vec3::Y, Vec3::NEG_Z),
        3 => (Vec3::NEG_Y, Vec3::Z),
        4 => (Vec3::Z, Vec3::Y),
        5 => (Vec3::NEG_Z, Vec3::Y),
        _ => unreachable!("a cube has six faces"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mirrored_face_camera_rays_match_the_shared_cube_convention() {
        let uv = Vec2::new(0.37, -0.21);
        for face in 0..6 {
            let (direction, up) = face_axes(face);
            let transform = GlobalTransform3D {
                rotation: Quat::from_mat3(&Mat3::from_cols(up.cross(direction), up, direction)),
                ..Default::default()
            };
            let camera = Camera3D {
                projection: Projection::Perspective {
                    fov_y: std::f32::consts::FRAC_PI_2,
                    aspect: 1.0,
                    near: 0.05,
                    far: 1000.0,
                },
                ..Default::default()
            };
            // The copy mirrors X; texture V down maps to clip Y up.
            let inverse = (camera.projection_matrix() * camera.view_matrix(&transform)).inverse();
            let got = inverse
                .project_point3(Vec3::new(-uv.x, -uv.y, 0.5))
                .normalize();
            let expected = match face {
                0 => Vec3::new(1.0, -uv.y, -uv.x),
                1 => Vec3::new(-1.0, -uv.y, uv.x),
                2 => Vec3::new(uv.x, 1.0, uv.y),
                3 => Vec3::new(uv.x, -1.0, -uv.y),
                4 => Vec3::new(uv.x, -uv.y, 1.0),
                _ => Vec3::new(-uv.x, -uv.y, -1.0),
            }
            .normalize();
            assert!(
                (got - expected).length() < 0.00001,
                "face{face}: {got:?} vs {expected:?}"
            );
        }
    }
}
