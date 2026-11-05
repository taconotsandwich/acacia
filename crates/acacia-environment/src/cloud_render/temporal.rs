use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::{BufferUsages, GpuError, TextureHandle, api::Buffer, api::BufferDescriptor};
use acacia_render::{
    CurrentViewHistory, RenderConvergence, RenderGraph, camera::CurrentRenderView,
};
use acacia_render3d::CloudQuality;
use glam::Mat4;

use super::history::{CloudCompatibility, CloudFrame, CloudHistory, FIELDS, PreviousCloudFrame};
use super::{BACKGROUND, CloudRender, DEPTH, METADATA, PreparedCloudView, TRANSPORT};

pub(super) const PREVIOUS: [&str; 4] = [
    "cloud_previous_surface",
    "cloud_previous_background",
    "cloud_previous_depth",
    "cloud_previous_metadata",
];
pub(super) const RAW: [&str; 4] = [TRANSPORT, BACKGROUND, DEPTH, METADATA];

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct CloudTemporalParams {
    previous_view_projection: [[f32; 4]; 4],
    previous_inverse: [[f32; 4]; 4],
    wind_exposure: [f32; 4],
    layer: [f32; 4],
    jitter: [f32; 2],
    depth_jitter: [u32; 2],
    control: [u32; 4],
    output_size: [u32; 4],
}

const _: () = {
    assert!(std::mem::size_of::<CloudTemporalParams>() == 208);
    assert!(std::mem::offset_of!(CloudTemporalParams, jitter) == 160);
    assert!(std::mem::offset_of!(CloudTemporalParams, depth_jitter) == 168);
    assert!(std::mem::offset_of!(CloudTemporalParams, control) == 176);
};

pub(super) struct TemporalPass {
    pub buffer: Buffer,
    pub previous: Option<[TextureHandle; 4]>,
    params: CloudTemporalParams,
    noise: Arc<[acacia_gpu::api::Texture; 2]>,
    convergence: Option<Arc<RenderConvergence>>,
    previous_time: Option<f64>,
    frame: Option<CloudFrame>,
    state: Option<Arc<CloudHistory>>,
    pub attempt: Arc<super::history::CloudAttempt>,
}

impl TemporalPass {
    pub fn prepare(
        graph: &mut RenderGraph,
        world: &World,
        prepared: &PreparedCloudView,
        quality: CloudQuality,
        target: acacia_material::PipelineTarget,
    ) -> Result<Self, GpuError> {
        let gpu = world.resource::<acacia_gpu::GpuDevice>();
        let (_, _, width, height) = graph.native_output_rect();
        let output_size = (width, height);
        let mut convergence_state = None;
        let mut frame = None;
        let mut state = None;
        let mut previous: Option<PreviousCloudFrame> = None;
        if quality != CloudQuality::Reference && !prepared.capture {
            if let (Some(history), Some(view)) = (
                world.get_resource::<CurrentViewHistory>(),
                world.get_resource::<CurrentRenderView>(),
            ) {
                let cloud_state = history.state().get_or_default::<CloudHistory>();
                let mut current = CloudFrame {
                    compatibility: CloudCompatibility::new(
                        prepared.physical,
                        prepared.weather,
                        prepared.sky,
                        prepared.wind,
                        quality,
                    ),
                    target,
                    frame_index: history.frame_index(),
                    phase: 0,
                    size: output_size,
                    view_projection: view.view_projection,
                    rays: world
                        .get_resource::<acacia_material::CameraUniformBuffer>()
                        .filter(|camera| {
                            world
                                .get_resource::<acacia_render3d::SceneCameraBuffer>()
                                .is_some_and(|scene| scene.0 == camera.buffer)
                        })
                        .and_then(|camera| camera.published_uniforms())
                        .filter(|camera| camera.frame_index == history.frame_index() as u32)
                        .filter(|camera| {
                            Mat4::from_cols_array_2d(&camera.view_proj) == view.view_projection
                        })
                        .and_then(|camera| super::history::CloudRayKey::new(&camera)),
                    time: prepared.time,
                    delta: prepared.delta,
                    pre_exposure: prepared.pre_exposure,
                };
                previous = cloud_state.previous(gpu.id(), &history, &current, &prepared.noise);
                cloud_state.begin_attempt(gpu.id(), &prepared.attempt);
                if let Some(previous) = previous.as_ref() {
                    current.phase = previous.frame.phase.saturating_add(1);
                }
                let convergence = history.state().get_or_default::<RenderConvergence>();
                if previous.is_none() {
                    convergence.invalidate();
                }
                convergence_state = Some(convergence);
                frame = Some(current);
                state = Some(cloud_state);
            }
        }
        let previous_time = previous.as_ref().map(|previous| previous.frame.time);
        let reprojection = previous.as_ref().map(|previous| previous.reprojection);
        let params = CloudTemporalParams {
            previous_view_projection: reprojection
                .map_or(Mat4::IDENTITY, |p| p.previous_view_projection)
                .to_cols_array_2d(),
            previous_inverse: reprojection
                .map_or(Mat4::IDENTITY, |p| p.previous_inverse)
                .to_cols_array_2d(),
            wind_exposure: reprojection.map_or([0.0, 0.0, 0.0, 1.0], |p| {
                p.wind_delta.extend(p.exposure_ratio).to_array()
            }),
            layer: [
                prepared.physical.layer[0],
                prepared.physical.layer[1],
                prepared.physical.optics[2],
                0.25,
            ],
            jitter: [0.0; 2],
            depth_jitter: [0; 2],
            control: [
                u32::from(previous.is_some())
                    | (u32::from(reprojection.is_some_and(|p| p.stationary_background)) << 1)
                    | (reprojection
                        .and_then(|p| p.parallel_axis)
                        .map_or(0, |axis| axis + 1)
                        << 2),
                u32::from(quality == CloudQuality::High && previous.is_some()),
                0,
                0,
            ],
            output_size: [width, height, 0, 0],
        };
        let buffer = gpu.create_buffer(&BufferDescriptor {
            label: Some("cloud temporal view"),
            size: std::mem::size_of::<CloudTemporalParams>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        })?;
        let previous = previous.map(|previous| previous.fields);
        if let Some(fields) = previous {
            for (name, handle) in PREVIOUS.into_iter().zip(fields) {
                graph.import_texture(name, handle);
            }
        }
        Ok(Self {
            buffer,
            params,
            noise: Arc::clone(&prepared.noise),
            convergence: convergence_state,
            previous_time,
            previous,
            frame,
            state,
            attempt: Arc::clone(&prepared.attempt),
        })
    }

    /// The graph allocated RAW before recording. Populate this output's
    /// unique buffer once, before its march binds it; dependent resolve
    /// recording reuses the same buffer without another write or cache.
    pub fn populate_march_params(
        &self,
        resources: &acacia_render::RenderResources<'_>,
        raw_size: (u32, u32),
        depth_size: (u32, u32),
    ) -> Result<(), GpuError> {
        if raw_size.0.checked_mul(depth_size.0).is_none()
            || raw_size.1.checked_mul(depth_size.1).is_none()
        {
            return Err(GpuError::Command(
                "cloud depth footprint exceeds the exact integer coordinate range".into(),
            ));
        }
        let output_size = (self.params.output_size[0], self.params.output_size[1]);
        let (phases, jitter, checkerboard) = sampling(
            raw_size,
            output_size,
            self.frame.as_ref().map_or(0, |frame| frame.frame_index),
        );
        let mut params = self.params;
        params.jitter = [jitter.x, jitter.y];
        params.depth_jitter = [
            depth_jitter(jitter.x, depth_size.0),
            depth_jitter(jitter.y, depth_size.1),
        ];
        params.control[2] = checkerboard;
        params.control[3] = phases;
        params.output_size[2] = raw_size.0;
        params.output_size[3] = raw_size.1;
        resources
            .gpu
            .write_buffer(&self.buffer, 0, bytemuck::bytes_of(&params))?;
        if let (Some(frame), Some(convergence)) = (self.frame.as_ref(), self.convergence.as_ref()) {
            convergence.request_frames(frame.remaining_frames(phases));
            if frame.requests_animation_frame(self.previous_time) {
                convergence.request_animation_frame();
            }
        }
        Ok(())
    }

    pub fn add_resolve(
        self: Arc<Self>,
        graph: &mut RenderGraph,
        state: &CloudRender,
        camera: acacia_gpu::BufferHandle,
    ) {
        let Some(frame) = self.frame else {
            return;
        };
        let Some(gpu) = state.gpu.clone() else {
            return;
        };
        let Some(inputs) = state
            .prepared
            .as_ref()
            .map(|prepared| prepared.inputs.clone())
        else {
            return;
        };
        graph.add_compute_pass("cloud_resolve", |builder| {
            for name in RAW.into_iter().chain(["depth"]) {
                builder.read(name);
            }
            if self.previous.is_some() {
                for name in PREVIOUS {
                    builder.read(name);
                }
            }
            for (index, name) in FIELDS.into_iter().enumerate() {
                let format = if index < 2 {
                    acacia_gpu::api::TextureFormat::Rgba16Float
                } else {
                    acacia_gpu::api::TextureFormat::Rgba32Float
                };
                builder.write_color_fixed(name, format, frame.size.0, frame.size.1);
            }
            builder.set_compute_execute(move |context, resources| {
                if !self.attempt.ready(false) {
                    return;
                }
                let result =
                    gpu.temporal
                        .resolve(context.pass(), resources, camera, &inputs, &self);
                self.attempt
                    .finish(super::history::CloudStage::Resolve, &result);
                match result {
                    Ok(fields) => self.state.as_ref().unwrap().record(
                        resources.gpu.id(),
                        frame,
                        fields,
                        &self.attempt,
                        &self.noise,
                    ),
                    Err(error) => tracing::error!("Cloud resolve failed: {error}"),
                }
            });
        });
        for name in FIELDS {
            graph.keep_texture(name);
        }
    }
}

// The checked grid products and current quality scales bound extents below
// 2^18, so a 24-bit f32 significand times the integer extent is exact in f64.
pub(super) fn depth_jitter(jitter: f32, extent: u32) -> u32 {
    (f64::from(jitter.abs()) * f64::from(extent)).ceil() as u32
}

pub(super) fn sampling(
    raw_size: (u32, u32),
    output_size: (u32, u32),
    frame_index: u64,
) -> (u32, glam::Vec2, u32) {
    let phases = acacia_render::jitter::jitter_phase_count(raw_size, output_size);
    let index = frame_index.saturating_sub(1);
    let jitter = if frame_index > 0 {
        acacia_render::jitter::jitter_pixels(index, phases)
    } else {
        glam::Vec2::ZERO
    };
    // Alternate cells within each jitter period and reverse their phase
    // assignment next period, covering every phase without long refresh gaps.
    let period = u64::from(phases.max(1));
    let checkerboard = (((index % period) & 1) ^ ((index / period) & 1)) as u32;
    (phases, jitter, checkerboard)
}
