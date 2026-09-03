//! The device, the pipeline, and the one call that renders a frame and reads
//! it back. Everything here is the apparatus rather than a claim.

use std::sync::Arc;

use acacia_gpu::api::{
    Color, CommandEncoderDescriptor, Extent3d, LoadOp, Operations, RenderPassColorAttachment,
    RenderPassDescriptor, StoreOp, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages, TextureViewDescriptor,
};
use acacia_gpu::test_helpers::{
    classify_probe, gpu_requirement, GpuFacts, GpuProbeDisposition, GpuProbeFailure,
    REQUIRE_GPU_ENV,
};
use acacia_gpu::{read_texture_rgba8, GpuDevice};
use acacia_shader::ShaderLibrary;
use acacia_ui_paint::{
    UiGpuBuffers, UiImageGpuInstance, UiPipelineRes, UiSurfacePlanarUpload, UiTextInstance,
};
use acacia_video::{FramePayload, VideoFrame, Yuv420Planes};

/// One ordinary 64x64 canonical-profile clip, decoded through the same registry
/// playback uses.
pub(crate) const FIXTURE: &[u8] =
    include_bytes!("../../../acacia-video/src/decode/fixtures/stereo_audio.webm");

/// A draw list names video surfaces `video:<n>`. One is enough here.
pub(crate) const SURFACE: u32 = 0;

pub(crate) const SURFACE_KEY: &str = "video:0";

/// The Apple M4 wgpu/Metal fixture run measured a maximum one-level channel
/// difference across both RGBA8 target formats. Anything larger is a real
/// disagreement about the colour rather than target quantization.
pub(crate) const TOLERANCE: u8 = 1;

/// The GPU the baked library was compiled for.
///
/// Mirrors the editor runtime's own offscreen device rather than
/// `acacia_gpu::test_helpers`: the native default on macOS is Metal, and the
/// library baked into this crate holds wgpu artifacts.
pub(crate) fn wgpu_gpu() -> Option<GpuDevice> {
    let config = acacia_gpu::adapter::graphics_config_from_adapter_env()
        .unwrap_or_else(|error| panic!("invalid GPU adapter policy: {error}"));
    let result = GpuDevice::new_with_backend_factory(
        None,
        &config,
        "wgpu",
        Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
    )
    .and_then(|device| acacia_gpu::adapter::validate_gpu_adapter(device, config.adapter.software))
    .map_err(|error| GpuProbeFailure::from_gpu_error(&error));

    match classify_probe(gpu_requirement(), &result) {
        GpuProbeDisposition::Run => {
            let device = result.expect("a runnable GPU probe has a device");
            eprintln!("{}", GpuFacts::from_device(&device).evidence_line());
            Some(device)
        }
        GpuProbeDisposition::Skip => {
            let Err(failure) = result else {
                unreachable!("a skipped GPU probe has a reason");
            };
            eprintln!("skip: {}", failure.evidence_line());
            None
        }
        GpuProbeDisposition::Fail => {
            let Err(failure) = result else {
                unreachable!("a failed GPU probe has a reason");
            };
            panic!(
                "{REQUIRE_GPU_ENV}=1 requires a usable GPU: {}",
                failure.evidence_line()
            );
        }
    }
}

pub(crate) fn shader_library() -> ShaderLibrary {
    ShaderLibrary::decode(include_bytes!(env!(
        "ACACIA_EDITOR_RUNTIME_SHADER_LIBRARY_PATH"
    )))
    .expect("the baked editor runtime shader library must decode")
}

pub(crate) fn planes_of(frame: &VideoFrame) -> &Yuv420Planes {
    match &frame.payload {
        FramePayload::Yuv420Planar(planes) => planes,
        payload => panic!("the canonical profile decodes to planar YUV, got {payload:?}"),
    }
}

/// One UI pipeline and one surface's GPU state, reused across frames.
///
/// Built once per target format because building it is what compiling every UI
/// shader costs; the per-frame work is the uploads and the pass, which is the
/// part under test anyway.
pub(crate) struct Presenter {
    pipeline_res: UiPipelineRes,
    buffers: UiGpuBuffers,
}

impl Presenter {
    pub(crate) fn new(gpu: &GpuDevice, shaders: &ShaderLibrary, format: TextureFormat) -> Self {
        let pipeline_res = UiPipelineRes::new(
            gpu,
            shaders,
            format,
            acacia_render::RenderTargetSettings::default().depth_format,
        )
        .expect("the baked library must carry every UI pipeline");
        let mut buffers = UiGpuBuffers::new();
        buffers
            .ensure_buffers(gpu, 1, 0, 0, 0, 1, &pipeline_res)
            .expect("allocate the view and image instance buffers");
        Self {
            pipeline_res,
            buffers,
        }
    }

    /// Render one frame into an offscreen target the size of the picture and
    /// read it back as tightly packed RGBA8, the same layout
    /// `VideoFrame::to_rgba8` produces.
    pub(crate) fn present(&mut self, gpu: &GpuDevice, frame: &VideoFrame) -> Vec<u8> {
        let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        self.present_with(gpu, frame, (frame.width, frame.height), identity)
    }

    /// The same, with the target size and the sample transform named.
    ///
    /// A rotated or cropped frame is presented into a target the shape it is
    /// *displayed* at rather than the shape it is coded at, which is the whole
    /// difference the geometry makes.
    pub(crate) fn present_with(
        &mut self,
        gpu: &GpuDevice,
        frame: &VideoFrame,
        (width, height): (u32, u32),
        sample_transform: [f32; 6],
    ) -> Vec<u8> {
        self.buffers
            .upload_view_matrix(gpu, width as f32, height as f32)
            .expect("upload the view matrix");
        // One quad covering the target exactly, so a readback pixel is a frame
        // pixel and no resampling stands between the shader and the oracle.
        self.buffers
            .upload_image_instances(
                gpu,
                &[UiImageGpuInstance::direct(UiTextInstance {
                    position: [0.0, 0.0],
                    size: [width as f32, height as f32],
                    uv_min: [0.0, 0.0],
                    uv_max: [1.0, 1.0],
                    color: [1.0, 1.0, 1.0, 1.0],
                })],
            )
            .expect("upload the surface quad");

        let planes = planes_of(frame);
        self.buffers
            .upload_surface_planes(
                gpu,
                &self.pipeline_res,
                UiSurfacePlanarUpload {
                    key: SURFACE,
                    width: frame.width,
                    height: frame.height,
                    y: &planes.y,
                    u: &planes.u,
                    v: &planes.v,
                    y_stride: planes.y_stride,
                    uv_stride: planes.uv_stride,
                    yuv_conversion_matrix: frame.color.yuv_conversion_matrix(),
                    gamut_conversion_matrix: frame.color.gamut_conversion_matrix(),
                    src_transfer_function: frame.color.src_transfer_function(),
                    sample_transform,
                },
            )
            .expect("upload the frame planes");

        let target = gpu
            .create_texture(&TextureDescriptor {
                label: Some("video presentation target"),
                size: Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: self.pipeline_res.target_format,
                usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
                view_formats: &[],
            })
            .expect("create the presentation target");
        let view = target.create_view(&TextureViewDescriptor::default());

        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("video presentation"),
        });
        {
            let attachments = [Some(RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.0,
                    }),
                    store: StoreOp::Store,
                },
            })];
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("video presentation"),
                color_attachments: &attachments,
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline_res.video_pipeline);
            pass.set_bind_group(
                0,
                self.buffers
                    .image_bg
                    .as_ref()
                    .expect("the image view bind group"),
                &[0],
            );
            pass.set_bind_group(
                1,
                self.buffers
                    .image_bind_group(SURFACE_KEY)
                    .expect("the surface plane bind group"),
                &[],
            );
            pass.draw(0..6, 0..1);
        }
        gpu.submit(encoder.finish())
            .expect("submit the presentation pass");

        read_texture_rgba8(gpu, &target, width, height)
    }
}

pub(crate) fn channels_match(got: &[u8], want: &[u8]) -> bool {
    got.iter()
        .zip(want)
        .all(|(a, b)| a.abs_diff(*b) <= TOLERANCE)
}
