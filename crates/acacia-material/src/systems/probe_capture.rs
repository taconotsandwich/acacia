use super::*;
use acacia_app::RenderLayerMask;
use acacia_ecs::{Resource, World};
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::{CurrentRenderCamera, CurrentRenderZones, CurrentViewHistory, RenderFrame};
use acacia_render3d::{CameraLens, CaptureCamera3D, ProjectionType};
use glam::{Mat3, Quat};

fn restore<T: Resource>(world: &mut World, resource: Option<T>) {
    world.remove_resource::<T>();
    if let Some(resource) = resource {
        world.insert_resource(resource);
    }
}

/// Preserve the already prepared default view as well as authored camera jobs.
/// Success and reported capture errors restore through the existing uploads.
pub(crate) fn with_probe_capture_state<R>(world: &mut World, capture: impl FnOnce(&mut World) -> R) -> R {
    let camera = world.remove_resource::<CurrentRenderCamera>();
    let view = world.remove_resource::<CurrentRenderView>();
    let output = world.remove_resource::<CurrentRenderCameraOutput>();
    let zones = world.remove_resource::<CurrentRenderZones>();
    let history = world.remove_resource::<CurrentViewHistory>();
    let cloud_shadow = world.remove_resource::<acacia_light3d::CloudShadowView>();
    let snapshot = world.remove_resource::<CaptureCamera3D>();
    let draws = world.remove_resource::<DrawLists>();
    let visibility = world.remove_resource::<VisibilityBitset3D>();
    let opaque_batches = world.remove_resource::<crate::OpaqueBatches>();
    let uniforms = world
        .get_resource::<CameraUniformBuffer>()
        .and_then(|buffer| buffer.snapshot());
    let cascades = world
        .get_resource::<acacia_light3d::shadow::ShadowState>()
        .map(|state| state.cascades.clone());
    world.insert_resource(DrawLists::default());
    world.insert_resource(VisibilityBitset3D::default());
    world.insert_resource(crate::OpaqueBatches::empty());

    let result = capture(world);

    restore(world, snapshot);
    restore(world, camera);
    restore(world, view);
    restore(world, output);
    restore(world, zones);
    restore(world, history);
    restore(world, cloud_shadow);
    restore(world, draws);
    restore(world, visibility);
    restore(world, opaque_batches);
    if let Some(uniforms) = uniforms {
        queue_camera_uniforms(world, &uniforms);
    }
    finalize_camera_draws(world);
    if let Some(cascades) = cascades {
        crate::shadow_feature::restore_cascades(world, cascades);
    }
    result
}

pub(crate) struct ProbeFace {
    pub face: u32,
    job: CameraRenderJob,
    view: CurrentRenderView,
    zone_query: Option<acacia_zone::ZoneQuery>,
}

impl ProbeFace {
    pub fn receiver(&self) -> acacia_render::PlannedRenderView {
        acacia_render::PlannedRenderView {
            camera_entity: Some(self.job.entity),
            inverse_view_projection: self.view.view_projection.inverse(),
            clip_margin: Vec2::ZERO,
            zones: self
                .zone_query
                .clone()
                .map(|query| CurrentRenderZones { query, anchor: None }),
            environment_effects: self.job.settings.environment_effects,
            capture: true,
        }
    }
}

/// Construct each retained face once for both receiver planning and rendering.
pub(crate) fn plan_probe_face(
    world: &World,
    entity: Entity,
    position: Vec3,
    culling_mask: u32,
    face: u32,
) -> ProbeFace {
    let (direction, up) = face_axes(face);
    let transform = acacia_ecs::engine::world_transform_3d(
        position,
        Quat::from_mat3(&Mat3::from_cols(up.cross(direction), up, direction)),
        Vec3::ONE,
    );
    let camera = Camera3D::default()
        .with_projection_type(ProjectionType::Perspective)
        .with_aspect(1.0)
        .and_then(|camera| {
            camera.with_lens(
                CameraLens::default()
                    .with_field_of_view(std::f32::consts::FRAC_PI_2)
                    .with_near_clip(0.05)
                    .with_far_clip(1000.0),
            )
        })
        .expect("a cube face frames a square right angle")
        .with_culling_mask(RenderLayerMask::new(culling_mask))
        .with_target_texture(acacia_core::TextureRef::nil())
        .expect("nil target texture is valid");
    let settings = ActiveCameraSettings {
        viewport: CameraViewport::FULL,
        clear_mode: CameraClearMode::Sky,
        color_clear: Some(acacia_rhi::Color::BLACK),
        clear_depth: true,
        draws_sky: true,
        environment_effects: acacia_render::EnvironmentEffects::ALL,
        pre_exposure: 1.0,
        target_texture: None,
        renderer: None,
        culling_mask: RenderLayerMask::new(culling_mask),
    };
    let zone_query = acacia_zone::engine::query_zones_3d(world, position, acacia_zone::ZoneLayerMask::ALL)
        .ok()
        .map(acacia_zone::ZoneQuery::Query3D);
    let job = CameraRenderJob {
        entity,
        camera,
        transform,
        settings,
        zone_query: zone_query.clone(),
        zone_anchor: None,
        is_main: false,
    };
    let view = acacia_render3d::current_render_view_from_camera_3d(entity, &job.camera, &job.transform, None);
    ProbeFace {
        face,
        job,
        view,
        zone_query,
    }
}

pub(crate) fn render_probe_face(world: &mut World, frame: &mut RenderFrame<'_>, face: &ProbeFace, target: u64) -> bool {
    let mut job = face.job.clone();
    job.camera
        .set_target_texture(acacia_core::engine::texture_ref_from_parts(
            acacia_core::engine::TextureRefParts::RuntimeRenderTexture(target),
        ))
        .expect("render texture target is valid");
    job.settings.target_texture = Some(target);
    let mut view = face.view;
    view.target_texture = Some(target);
    let output = job
        .render_output(Some(view))
        .with_capture(true)
        .with_zone_query(face.zone_query.clone())
        .with_zone_anchor(None);
    world.insert_resource(CaptureCamera3D {
        entity: job.entity,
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
#[path = "../tests/systems/probe_capture/mod.rs"]
mod tests;
