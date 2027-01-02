use super::*;
use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
use acacia_ecs::Active;

#[derive(Clone, Copy)]
pub(super) struct ActiveCameraSettings {
    pub(super) viewport: CameraViewport,
    pub(super) clear_mode: CameraClearMode,
    pub(super) color_clear: Option<acacia_rhi::Color>,
    pub(super) clear_depth: bool,
    pub(super) draws_sky: bool,
    pub(super) environment_effects: acacia_render::camera::EnvironmentEffects,
    pub(super) pre_exposure: f32,
    pub(super) target_texture: Option<u64>,
    pub(super) renderer: Option<acacia_core::AssetId>,
    pub(super) culling_mask: acacia_app::RenderLayerMask,
}

#[derive(Clone)]
pub(super) struct CameraRenderJob {
    pub(super) entity: Entity,
    pub(super) camera: Camera3D,
    pub(super) transform: WorldTransform3D,
    pub(super) settings: ActiveCameraSettings,
    pub(super) zone_query: Option<acacia_zone::ZoneQuery>,
    pub(super) zone_anchor: Option<Entity>,
    pub(super) is_main: bool,
}

impl ActiveCameraSettings {
    pub(super) fn render_output(
        self,
        camera_entity: Option<Entity>,
        is_main_camera: bool,
        view: Option<acacia_render::CurrentRenderView>,
    ) -> acacia_render::RenderOutputDescriptor {
        acacia_render::RenderOutputDescriptor::new(camera_entity, view)
            .with_is_main_camera(is_main_camera)
            .with_viewport(self.viewport)
            .with_clear_mode(self.clear_mode)
            .with_color_clear(self.color_clear)
            .with_clear_depth(self.clear_depth)
            .with_draws_sky(self.draws_sky)
            .with_environment_effects(self.environment_effects)
            .with_pre_exposure(self.pre_exposure)
            .with_target_texture(self.target_texture)
            .with_renderer(self.renderer)
            .with_kind(camera_entity.map(|_| acacia_render::CameraSourceKind::Camera3D))
            .with_culling_mask(self.culling_mask)
    }
}

pub(super) fn clear_component(value: f32, default: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0) as f64
    } else {
        default
    }
}

/// The factor `camera` scales scene light by this frame, in the exposure
/// mode it resolves to.
fn pre_exposure(world: &acacia_ecs::World, entity: Entity, camera: &Camera3D) -> f32 {
    acacia_render3d::camera_3d_exposure(world, entity, camera).pre_exposure
}

fn camera_settings_with_pre_exposure(
    world: &acacia_ecs::World,
    camera: &Camera3D,
    pre_exposure: f32,
) -> ActiveCameraSettings {
    let clear_color = camera.clear_color().to_linear();
    let (color_clear, clear_depth, draws_sky) = match camera.clear_mode() {
        CameraClearMode::Sky => (Some(acacia_rhi::Color::BLACK), true, true),
        CameraClearMode::SolidColor => (
            Some(acacia_rhi::Color {
                r: clear_component(clear_color.x, 0.0),
                g: clear_component(clear_color.y, 0.0),
                b: clear_component(clear_color.z, 0.0),
                a: clear_component(clear_color.w, 1.0),
            }),
            true,
            false,
        ),
        CameraClearMode::DepthOnly => (None, true, false),
        CameraClearMode::DontClear | _ => (None, false, false),
    };

    ActiveCameraSettings {
        viewport: camera.viewport(),
        clear_mode: camera.clear_mode(),
        color_clear,
        clear_depth,
        draws_sky: draws_sky
            && camera
                .environment_effects()
                .contains(acacia_render::EnvironmentEffects::SKY),
        environment_effects: camera.environment_effects(),
        pre_exposure,
        target_texture: acacia_render::render_texture_asset::resolve_camera_target(world, camera.target_texture())
            .handle_bits(),
        renderer: named_renderer(camera),
        culling_mask: camera.culling_mask(),
    }
}

/// The renderer asset `camera` names, or `None` for the project default.
fn named_renderer(camera: &Camera3D) -> Option<acacia_core::AssetId> {
    let renderer = camera.renderer();
    (!renderer.is_nil()).then(|| renderer.id())
}

fn overlay_camera_settings_with_pre_exposure(
    world: &acacia_ecs::World,
    camera: &Camera3D,
    pre_exposure: f32,
) -> ActiveCameraSettings {
    let clear_depth = camera.clear_mode() != CameraClearMode::DontClear;
    ActiveCameraSettings {
        viewport: camera.viewport(),
        clear_mode: camera.clear_mode(),
        color_clear: None,
        clear_depth,
        draws_sky: false,
        environment_effects: camera.environment_effects(),
        pre_exposure,
        target_texture: acacia_render::render_texture_asset::resolve_camera_target(world, camera.target_texture())
            .handle_bits(),
        renderer: named_renderer(camera),
        culling_mask: camera.culling_mask(),
    }
}

pub(super) fn camera_settings(world: &acacia_ecs::World, entity: Entity, camera: &Camera3D) -> ActiveCameraSettings {
    camera_settings_with_pre_exposure(world, camera, pre_exposure(world, entity, camera))
}

#[allow(dead_code)]
pub(super) fn overlay_camera_settings(
    world: &acacia_ecs::World,
    entity: Entity,
    camera: &Camera3D,
) -> ActiveCameraSettings {
    overlay_camera_settings_with_pre_exposure(world, camera, pre_exposure(world, entity, camera))
}

pub(super) fn active_camera_settings(world: &acacia_ecs::World) -> ActiveCameraSettings {
    let exclusive = ExclusiveCamera3D::of(world);
    let mut best: Option<(i32, ActiveCameraSettings)> = None;
    world.query_each::<(Entity, &Camera3D, &WorldTransform3D), Active, ()>(|(entity, camera, _)| {
        if camera.render_type() == CameraRenderType::Base
            && ExclusiveCamera3D::admits(exclusive.as_ref(), entity)
            && acacia_render::render_texture_asset::resolve_camera_target(world, camera.target_texture()).is_ready()
            && best.as_ref().is_none_or(|(priority, _)| camera.priority() > *priority)
        {
            best = Some((camera.priority(), camera_settings(world, entity, camera)));
        }
    });

    best.map(|(_, output)| output).unwrap_or(ActiveCameraSettings {
        viewport: CameraViewport::FULL,
        clear_mode: CameraClearMode::SolidColor,
        color_clear: Some(acacia_rhi::Color::BLACK),
        clear_depth: true,
        draws_sky: false,
        environment_effects: acacia_render::camera::EnvironmentEffects::ALL,
        pre_exposure: 1.0,
        target_texture: None,
        renderer: None,
        culling_mask: acacia_app::RenderLayerMask::ALL,
    })
}

pub(super) fn camera_render_jobs(world: &acacia_ecs::World) -> Vec<CameraRenderJob> {
    let exclusive = ExclusiveCamera3D::of(world);
    let mut base_cameras = Vec::new();
    let mut overlay_cameras = Vec::new();
    world.query_each::<(Entity, &Camera3D, &WorldTransform3D), Active, ()>(|(entity, camera, transform)| {
        if !ExclusiveCamera3D::admits(exclusive.as_ref(), entity)
            || !acacia_render::render_texture_asset::resolve_camera_target(world, camera.target_texture()).is_ready()
        {
            return;
        }
        let (zone_query, zone_anchor) =
            acacia_render3d::camera_3d_zone_query(world, entity, camera, Some(transform.position().to_glam()));
        let pre_exposure =
            acacia_render3d::camera_3d_exposure_for_query(world, entity, camera, zone_query.as_ref()).pre_exposure;
        let settings = match camera.render_type() {
            CameraRenderType::Base => camera_settings_with_pre_exposure(world, camera, pre_exposure),
            CameraRenderType::Overlay => overlay_camera_settings_with_pre_exposure(world, camera, pre_exposure),
        };
        let job = CameraRenderJob {
            entity,
            camera: camera.clone(),
            transform: *transform,
            settings,
            zone_query,
            zone_anchor,
            is_main: false,
        };

        match camera.render_type() {
            CameraRenderType::Base => base_cameras.push(job),
            CameraRenderType::Overlay => overlay_cameras.push((entity, job)),
        }
    });

    base_cameras.sort_by(|left, right| {
        left.camera
            .priority()
            .cmp(&right.camera.priority())
            .then_with(|| right.entity.index().cmp(&left.entity.index()))
    });
    let main_base =
        acacia_render3d::select_main_camera_3d(base_cameras.iter().map(|job| (job.entity, job.camera.clone(), ())))
            .map(|(entity, _, _)| entity);

    let overlay_stack = world.get_resource::<CameraOverlayStack>();
    let mut jobs = Vec::new();
    for mut base in base_cameras {
        base.is_main = Some(base.entity) == main_base;
        let base_entity = base.entity;
        jobs.push(base);

        if let Some(stack) = overlay_stack.as_deref() {
            for overlay_entity in stack.overlays(base_entity) {
                if let Some((_, overlay_job)) = overlay_cameras.iter().find(|(entity, _)| entity == overlay_entity) {
                    jobs.push(overlay_job.clone());
                }
            }
        }
    }

    jobs
}

/// Queue `uniforms` into the camera uniform buffer, or report that the
/// world has no buffer to queue them into.
pub(super) fn queue_camera_uniforms(world: &mut acacia_ecs::World, uniforms: &CameraUniforms) -> bool {
    if world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<FrameUploadBatch>().is_none()
        || world.get_resource::<CameraUniformBuffer>().is_none()
    {
        return false;
    }

    let mut camera_buf = world.remove_resource::<CameraUniformBuffer>().unwrap();
    let mut uploads = world.remove_resource::<FrameUploadBatch>().unwrap();
    {
        let buffers = world.resource::<BufferStore>();
        camera_buf.queue_upload(&mut uploads, &buffers, uniforms);
    }
    world.insert_resource(uploads);
    world.insert_resource(camera_buf);
    true
}

pub(super) fn flush_camera_uploads_for_job(world: &mut acacia_ecs::World) -> bool {
    if world.get_resource::<GpuDevice>().is_none() || world.get_resource::<FrameUploadBatch>().is_none() {
        if let Some(mut camera) = world.get_resource_mut::<CameraUniformBuffer>() {
            camera.invalidate_snapshot();
        }
        return false;
    }

    let mut uploads = world.remove_resource::<FrameUploadBatch>().unwrap();
    let mut camera = world.remove_resource::<CameraUniformBuffer>();
    let result = {
        let gpu = world.resource::<GpuDevice>();
        match (camera.as_mut(), world.get_resource::<BufferStore>()) {
            (Some(camera), Some(buffers)) => camera.submit_uploads(&gpu, &buffers, &mut uploads),
            (Some(camera), None) => {
                camera.invalidate_snapshot();
                uploads.submit(&gpu)
            }
            (None, _) => uploads.submit(&gpu),
        }
    };
    world.insert_resource(uploads);
    if let Some(camera) = camera {
        world.insert_resource(camera);
    }
    result.expect("validated camera buffer uploads")
}

impl CameraRenderJob {
    pub(super) fn render_output(
        &self,
        view: Option<acacia_render::CurrentRenderView>,
    ) -> acacia_render::RenderOutputDescriptor {
        self.settings
            .render_output(Some(self.entity), self.is_main, view)
            .with_zone_query(self.zone_query.clone())
            .with_zone_anchor(self.zone_anchor)
    }

    /// The job of the camera `output` renders, from the camera as it is now
    /// and the settings the output planned.
    pub(super) fn of_output(world: &acacia_ecs::World, output: &acacia_render::RenderOutputDescriptor) -> Option<Self> {
        let entity = output.camera_entity()?;
        let camera = world.get_component::<Camera3D>(entity)?.clone();
        let transform = *world.get_component::<WorldTransform3D>(entity)?;
        let settings = match camera.render_type() {
            CameraRenderType::Base => camera_settings_with_pre_exposure(world, &camera, output.pre_exposure()),
            CameraRenderType::Overlay => {
                overlay_camera_settings_with_pre_exposure(world, &camera, output.pre_exposure())
            }
        };
        Some(Self {
            entity,
            camera,
            transform,
            settings,
            zone_query: output.zone_query().cloned(),
            zone_anchor: output.zone_anchor(),
            is_main: output.is_main_camera(),
        })
    }
}
