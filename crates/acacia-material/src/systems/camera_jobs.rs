use super::*;

pub(super) struct ActiveCameraOutput {
    pub(super) viewport: CameraViewportPixels,
    pub(super) color_clear: Option<acacia_gpu::api::Color>,
    pub(super) clear_depth: bool,
    pub(super) draws_skybox: bool,
}

#[derive(Clone, Copy)]
pub(super) struct ActiveCameraSettings {
    pub(super) viewport: CameraViewport,
    pub(super) clear_mode: CameraClearMode,
    pub(super) color_clear: Option<acacia_gpu::api::Color>,
    pub(super) clear_depth: bool,
    pub(super) draws_skybox: bool,
    pub(super) target_texture: Option<u64>,
}

#[derive(Clone)]
pub(super) struct CameraRenderJob {
    pub(super) entity: Entity,
    pub(super) camera: Camera3D,
    pub(super) transform: GlobalTransform3D,
    pub(super) settings: ActiveCameraSettings,
    pub(super) is_main: bool,
}

impl ActiveCameraSettings {
    pub(super) fn output_for_target(
        self,
        target_width: u32,
        target_height: u32,
    ) -> ActiveCameraOutput {
        ActiveCameraOutput {
            viewport: self
                .viewport
                .pixel_rect(target_width.max(1), target_height.max(1)),
            color_clear: self.color_clear,
            clear_depth: self.clear_depth,
            draws_skybox: self.draws_skybox,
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

pub(super) fn camera_settings(camera: &Camera3D) -> ActiveCameraSettings {
    let (color_clear, clear_depth, draws_skybox) = match camera.clear_mode {
        CameraClearMode::Skybox => (Some(acacia_gpu::api::Color::BLACK), true, true),
        CameraClearMode::SolidColor => (
            Some(acacia_gpu::api::Color {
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
        draws_skybox,
        target_texture: (camera.target_texture != 0).then_some(camera.target_texture),
    }
}

pub(super) fn overlay_camera_settings(camera: &Camera3D) -> ActiveCameraSettings {
    let clear_depth = camera.clear_mode != CameraClearMode::DontClear;
    ActiveCameraSettings {
        viewport: camera.viewport,
        clear_mode: camera.clear_mode,
        color_clear: None,
        clear_depth,
        draws_skybox: false,
        target_texture: (camera.target_texture != 0).then_some(camera.target_texture),
    }
}

pub(super) fn active_camera_settings(world: &acacia_ecs::World) -> ActiveCameraSettings {
    let mut best: Option<(i32, ActiveCameraSettings)> = None;
    world.query_each::<(&Camera3D, &GlobalTransform3D), ()>(|(camera, _)| {
        if camera.enabled
            && camera.render_type == CameraRenderType::Base
            && best
                .as_ref()
                .is_none_or(|(priority, _)| camera.priority > *priority)
        {
            best = Some((camera.priority, camera_settings(camera)));
        }
    });

    best.map(|(_, output)| output)
        .unwrap_or(ActiveCameraSettings {
            viewport: CameraViewport::FULL,
            clear_mode: CameraClearMode::SolidColor,
            color_clear: Some(acacia_gpu::api::Color::BLACK),
            clear_depth: true,
            draws_skybox: false,
            target_texture: None,
        })
}

pub(super) fn camera_render_jobs(world: &acacia_ecs::World) -> Vec<CameraRenderJob> {
    let mut base_cameras = Vec::new();
    let mut overlay_cameras = Vec::new();
    world.query_each::<(Entity, &Camera3D, &GlobalTransform3D), ()>(
        |(entity, camera, transform)| {
            if !camera.enabled {
                return;
            }

            let job = CameraRenderJob {
                entity,
                camera: camera.clone(),
                transform: *transform,
                settings: camera_settings(camera),
                is_main: false,
            };

            match camera.render_type {
                CameraRenderType::Base => base_cameras.push(job),
                CameraRenderType::Overlay => overlay_cameras.push((
                    entity,
                    CameraRenderJob {
                        settings: overlay_camera_settings(camera),
                        ..job
                    },
                )),
            }
        },
    );

    base_cameras.sort_by_key(|job| job.camera.priority);
    let main_base = base_cameras.last().map(|job| job.entity);

    let overlay_stack = world.get_resource::<CameraOverlayStack>();
    let mut jobs = Vec::new();
    for mut base in base_cameras {
        base.is_main = Some(base.entity) == main_base;
        let base_entity = base.entity;
        jobs.push(base);

        if let Some(stack) = overlay_stack {
            for overlay_entity in stack.overlays(base_entity) {
                if let Some((_, overlay_job)) = overlay_cameras
                    .iter()
                    .find(|(entity, _)| entity == overlay_entity)
                {
                    jobs.push(overlay_job.clone());
                }
            }
        }
    }

    jobs
}

pub(super) fn ensure_camera_render_texture_target(
    world: &mut acacia_ecs::World,
    handle_bits: u64,
) -> Option<acacia_gpu::RenderTextureTarget> {
    use acacia_gpu::{Handle, RenderTexture, RenderTextureRegistry};

    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<RenderTextureRegistry>().is_none()
    {
        tracing::error!(
            "camera render target requires GpuDevice, TextureStore, and RenderTextureRegistry"
        );
        return None;
    }

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut render_textures = world.remove_resource::<RenderTextureRegistry>().unwrap();
    let handle: Handle<RenderTexture> = unsafe { Handle::from_bits(handle_bits) };
    let target = render_textures.ensure_gpu_target(handle, &gpu, &mut textures);
    if target.is_none() {
        tracing::error!("camera render target handle {handle_bits} is invalid");
    }
    world.insert_resource(gpu);
    world.insert_resource(textures);
    world.insert_resource(render_textures);
    target
}

pub(super) fn upload_camera_uniforms_for_job(
    world: &mut acacia_ecs::World,
    job: &CameraRenderJob,
) -> bool {
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<CameraUniformBuffer>().is_none()
    {
        return false;
    }

    let camera_buf = world.remove_resource::<CameraUniformBuffer>().unwrap();
    {
        let gpu = world.resource::<GpuDevice>();
        let buffers = world.resource::<BufferStore>();
        camera_buf.upload(gpu, buffers, &camera_uniforms(&job.camera, &job.transform));
    }
    world.insert_resource(camera_buf);
    true
}

pub(super) fn rebuild_visibility_for_camera(world: &mut acacia_ecs::World, job: &CameraRenderJob) {
    let frustum = job.camera.frustum(&job.transform);
    let mut visibility = world
        .remove_resource::<VisibilityBitset>()
        .unwrap_or_default();
    visibility.clear();

    let entities = world.all_entities().collect::<Vec<_>>();
    for entity in entities {
        let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
            continue;
        };
        let Some(mesh_filter) = world.get_component::<MeshFilter>(entity) else {
            continue;
        };
        let entity_layers = world
            .get_component::<Layers>(entity)
            .copied()
            .unwrap_or_default();
        if !entity_layers.intersects(job.camera.culling_mask) {
            continue;
        }
        let Some(mesh) = mesh_filter.mesh.get() else {
            continue;
        };
        let (center, radius) = bounding_sphere(&mesh.bounds, transform);
        visibility.set(entity.index(), frustum.contains_sphere(center, radius));
    }

    world.insert_resource(visibility);
}
