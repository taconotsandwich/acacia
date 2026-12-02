use super::*;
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
    pub(super) culling_mask: u32,
}

#[derive(Clone)]
pub(super) struct CameraRenderJob {
    pub(super) entity: Entity,
    pub(super) camera: Camera3D,
    pub(super) transform: GlobalTransform3D,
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
        acacia_render::RenderOutputDescriptor {
            camera_entity,
            is_main_camera,
            viewport: self.viewport,
            clear_mode: self.clear_mode,
            color_clear: self.color_clear,
            clear_depth: self.clear_depth,
            draws_sky: self.draws_sky,
            environment_effects: self.environment_effects,
            pre_exposure: self.pre_exposure,
            target_texture: self.target_texture,
            view,
            renderer: self.renderer,
            kind: camera_entity.map(|_| acacia_render::CameraSourceKind::Camera3D),
            culling_mask: self.culling_mask,
            zone_query: None,
            zone_anchor: None,
            capture: false,
        }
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
    acacia_render3d::camera3d_exposure(world, entity, camera).pre_exposure
}

fn camera_settings_with_pre_exposure(camera: &Camera3D, pre_exposure: f32) -> ActiveCameraSettings {
    let (color_clear, clear_depth, draws_sky) = match camera.clear_mode {
        CameraClearMode::Sky => (Some(acacia_rhi::Color::BLACK), true, true),
        CameraClearMode::SolidColor => (
            Some(acacia_rhi::Color {
                r: clear_component(camera.clear_color[0], 0.0),
                g: clear_component(camera.clear_color[1], 0.0),
                b: clear_component(camera.clear_color[2], 0.0),
                a: clear_component(camera.clear_color[3], 1.0),
            }),
            true,
            false,
        ),
        CameraClearMode::DepthOnly => (None, true, false),
        CameraClearMode::DontClear => (None, false, false),
    };

    ActiveCameraSettings {
        viewport: camera.viewport,
        clear_mode: camera.clear_mode,
        color_clear,
        clear_depth,
        draws_sky: draws_sky
            && camera
                .environment_effects
                .contains(acacia_render::EnvironmentEffects::SKY),
        environment_effects: camera.environment_effects,
        pre_exposure,
        target_texture: (camera.target_texture != 0).then_some(camera.target_texture),
        renderer: camera.renderer.asset(),
        culling_mask: camera.culling_mask,
    }
}

fn overlay_camera_settings_with_pre_exposure(camera: &Camera3D, pre_exposure: f32) -> ActiveCameraSettings {
    let clear_depth = camera.clear_mode != CameraClearMode::DontClear;
    ActiveCameraSettings {
        viewport: camera.viewport,
        clear_mode: camera.clear_mode,
        color_clear: None,
        clear_depth,
        draws_sky: false,
        environment_effects: camera.environment_effects,
        pre_exposure,
        target_texture: (camera.target_texture != 0).then_some(camera.target_texture),
        renderer: camera.renderer.asset(),
        culling_mask: camera.culling_mask,
    }
}

pub(super) fn camera_settings(world: &acacia_ecs::World, entity: Entity, camera: &Camera3D) -> ActiveCameraSettings {
    camera_settings_with_pre_exposure(camera, pre_exposure(world, entity, camera))
}

#[allow(dead_code)]
pub(super) fn overlay_camera_settings(
    world: &acacia_ecs::World,
    entity: Entity,
    camera: &Camera3D,
) -> ActiveCameraSettings {
    overlay_camera_settings_with_pre_exposure(camera, pre_exposure(world, entity, camera))
}

pub(super) fn active_camera_settings(world: &acacia_ecs::World) -> ActiveCameraSettings {
    let exclusive = ExclusiveCamera3D::of(world);
    let mut best: Option<(i32, ActiveCameraSettings)> = None;
    world.query_each::<(Entity, &Camera3D, &GlobalTransform3D), Active, ()>(|(entity, camera, _)| {
        if camera.render_type == CameraRenderType::Base
            && ExclusiveCamera3D::admits(exclusive.as_ref(), entity)
            && acacia_render::render_texture_asset::render_texture_ready::<Camera3D>(world, entity)
            && best.as_ref().is_none_or(|(priority, _)| camera.priority > *priority)
        {
            best = Some((camera.priority, camera_settings(world, entity, camera)));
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
        culling_mask: u32::MAX,
    })
}

pub(super) fn camera_render_jobs(world: &acacia_ecs::World) -> Vec<CameraRenderJob> {
    let exclusive = ExclusiveCamera3D::of(world);
    let mut base_cameras = Vec::new();
    let mut overlay_cameras = Vec::new();
    world.query_each::<(Entity, &Camera3D, &GlobalTransform3D), Active, ()>(|(entity, camera, transform)| {
        if !ExclusiveCamera3D::admits(exclusive.as_ref(), entity)
            || !acacia_render::render_texture_asset::render_texture_ready::<Camera3D>(world, entity)
        {
            return;
        }
        let (zone_query, zone_anchor) =
            acacia_render3d::camera3d_zone_query(world, entity, camera, Some(transform.position));
        let pre_exposure =
            acacia_render3d::camera3d_exposure_for_query(world, entity, camera, zone_query.as_ref()).pre_exposure;
        let settings = match camera.render_type {
            CameraRenderType::Base => camera_settings_with_pre_exposure(camera, pre_exposure),
            CameraRenderType::Overlay => overlay_camera_settings_with_pre_exposure(camera, pre_exposure),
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

        match camera.render_type {
            CameraRenderType::Base => base_cameras.push(job),
            CameraRenderType::Overlay => overlay_cameras.push((entity, job)),
        }
    });

    base_cameras.sort_by_key(|job| job.camera.priority);
    let main_base = base_cameras.last().map(|job| job.entity);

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

pub(super) enum FrameJob {
    Camera3D(Box<CameraRenderJob>),
    /// A camera of the kind [`acacia_render::InterleavedCameraJobs`] renders.
    Interleaved(Entity),
}

/// Order the jobs of another camera kind, given in render order with their
/// priorities, among the Camera3D jobs: each renders before the first base
/// camera of higher priority, so a base camera of equal priority and its
/// overlays render first.
pub(super) fn frame_jobs(jobs: Vec<CameraRenderJob>, interleaved: Vec<(Entity, i32)>) -> Vec<FrameJob> {
    let mut interleaved = interleaved.into_iter().peekable();
    let mut frame = Vec::new();
    for job in jobs {
        if job.camera.render_type == CameraRenderType::Base {
            while let Some((entity, _)) = interleaved.next_if(|(_, priority)| *priority < job.camera.priority) {
                frame.push(FrameJob::Interleaved(entity));
            }
        }
        frame.push(FrameJob::Camera3D(Box::new(job)));
    }
    frame.extend(interleaved.map(|(entity, _)| FrameJob::Interleaved(entity)));
    frame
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
        if let Some(camera) = world.get_resource_mut::<CameraUniformBuffer>() {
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

pub(super) fn rebuild_visibility_for_camera(world: &mut acacia_ecs::World, job: &CameraRenderJob) {
    let frustum = job.camera.frustum(&job.transform);
    let mut visibility = world.remove_resource::<VisibilityBitset3D>().unwrap_or_default();
    visibility.clear();

    world.query_each::<(
        Entity,
        &GlobalTransform3D,
        &MeshFilter3D,
        Option<&RenderLayers>,
        Option<&SkinnedMeshRenderer3D>,
    ), Active, ()>(|(entity, transform, mesh_filter, layers, skinned)| {
        if !layers.copied().unwrap_or_default().intersects(job.camera.culling_mask) {
            return;
        }
        let Some(mesh) = mesh_filter.mesh.get() else {
            return;
        };
        let (center, radius) = render_bounding_sphere(&mesh.bounds, transform, skinned);
        visibility.set(entity.index(), frustum.contains_sphere(center, radius));
    });

    world.insert_resource(visibility);
}

impl CameraRenderJob {
    pub(super) fn render_output(
        &self,
        view: Option<acacia_render::CurrentRenderView>,
    ) -> acacia_render::RenderOutputDescriptor {
        acacia_render::RenderOutputDescriptor {
            zone_query: self.zone_query.clone(),
            zone_anchor: self.zone_anchor,
            ..self.settings.render_output(Some(self.entity), self.is_main, view)
        }
    }
}
