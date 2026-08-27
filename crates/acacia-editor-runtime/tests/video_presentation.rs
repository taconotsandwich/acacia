//! What a video surface actually puts on screen.
//!
//! Presentation converts YUV in a fragment shader, so the conversion stopped
//! being covered by the decoder's own unit tests the moment it moved off the
//! CPU: the matrix has to survive a uniform in the layout the shader declares,
//! three planes have to land in the right textures at the right strides, and
//! the transfer function has to be applied exactly once. None of that fails to
//! compile when it is wrong, and none of it is visible from either side alone.
//!
//! So this renders surfaces through the real UI pipeline against the baked
//! shader library and reads the pixels back, with the decoder's own
//! `to_rgba8` as the oracle -- the editor still converts that way for poster
//! frames, and the two have to be the same picture.
//!
//! `#[ignore]`d like this crate's other GPU tests, so an ordinary package run
//! needs no adapter and the `GpuReadback` tier runs them with `--ignored`.

#![cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-video"
))]

use std::sync::Arc;

use acacia_gpu::api::{
    Color, CommandEncoderDescriptor, Extent3d, LoadOp, Operations, RenderPassColorAttachment,
    RenderPassDescriptor, StoreOp, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages, TextureViewDescriptor,
};
use acacia_gpu::{read_texture_rgba8, GpuDevice};
use acacia_shader::ShaderLibrary;
use acacia_ui_paint::{UiGpuBuffers, UiPipelineRes, UiSurfacePlanarUpload, UiTextInstance};
use acacia_video::{
    ColorMatrix, ColorPrimaries, ColorRange, FrameColor, FramePayload, TransferFunction, VideoClip,
    VideoFrame, Yuv420Planes,
};

/// One canonical-profile clip, 64x64 and six frames, decoded through the same
/// registry playback uses.
const FIXTURE: &[u8] = include_bytes!("../../acacia-video/src/decode/fixtures/tiny_av1_opus.webm");

/// A draw list names video surfaces `video:<n>`. One is enough here.
const SURFACE: u32 = 0;
const SURFACE_KEY: &str = "video:0";

/// Within one 8-bit step on every channel.
///
/// The shader converts in floats and the CPU path in fixed point, so the last
/// bit was never shared arithmetic; anything larger is a real disagreement
/// about the colour rather than rounding.
const TOLERANCE: u8 = 1;

/// The GPU the baked library was compiled for.
///
/// Mirrors the editor runtime's own offscreen device rather than
/// `acacia_gpu::test_helpers`: the native default on macOS is Metal, and the
/// library baked into this crate holds wgpu artifacts.
fn wgpu_gpu() -> Option<GpuDevice> {
    let config = acacia_gpu::adapter::graphics_config_from_adapter_env().ok()?;
    let device = GpuDevice::new_with_backend_factory(
        None,
        &config,
        "wgpu",
        Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
    )
    .ok()?;
    acacia_gpu::adapter::validate_gpu_adapter(device, config.adapter.software).ok()
}

fn shader_library() -> ShaderLibrary {
    ShaderLibrary::decode(include_bytes!(env!(
        "ACACIA_EDITOR_RUNTIME_SHADER_LIBRARY_PATH"
    )))
    .expect("the baked editor runtime shader library must decode")
}

fn planes_of(frame: &VideoFrame) -> &Yuv420Planes {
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
struct Presenter {
    pipeline_res: UiPipelineRes,
    buffers: UiGpuBuffers,
}

impl Presenter {
    fn new(gpu: &GpuDevice, shaders: &ShaderLibrary, format: TextureFormat) -> Self {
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

    /// Render one frame into an offscreen target and read it back as tightly
    /// packed RGBA8, the same layout `VideoFrame::to_rgba8` produces.
    fn present(&mut self, gpu: &GpuDevice, frame: &VideoFrame) -> Vec<u8> {
        let (width, height) = (frame.width, frame.height);
        self.buffers
            .upload_view_matrix(gpu, width as f32, height as f32)
            .expect("upload the view matrix");
        // One quad covering the target exactly, so a readback pixel is a frame
        // pixel and no resampling stands between the shader and the oracle.
        self.buffers
            .upload_image_instances(
                gpu,
                &[UiTextInstance {
                    position: [0.0, 0.0],
                    size: [width as f32, height as f32],
                    uv_min: [0.0, 0.0],
                    uv_max: [1.0, 1.0],
                    color: [1.0, 1.0, 1.0, 1.0],
                }],
            )
            .expect("upload the surface quad");

        let planes = planes_of(frame);
        self.buffers
            .upload_surface_planes(
                gpu,
                &self.pipeline_res,
                UiSurfacePlanarUpload {
                    key: SURFACE,
                    width,
                    height,
                    y: &planes.y,
                    u: &planes.u,
                    v: &planes.v,
                    y_stride: planes.y_stride,
                    uv_stride: planes.uv_stride,
                    yuv_conversion_matrix: frame.color.yuv_conversion_matrix(),
                    gamut_conversion_matrix: frame.color.gamut_conversion_matrix(),
                    src_transfer_function: frame.color.src_transfer_function(),
                    // The quad is the picture's own size, so every fit reduces
                    // to the identity here and this test stays about colour.
                    sample_transform: [1.0, 1.0, 0.0, 0.0],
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

/// A frame of one colour, with deliberately padded rows.
///
/// The padding carries a value that is not the picture, so a copy that took
/// the stride for the width would show it. `base` supplies the fields no test
/// varies -- `VideoFrame` is `#[non_exhaustive]`, which is the point: only a
/// decoder builds one from nothing.
fn flat_frame(base: &VideoFrame, luma: u8, cb: u8, cr: u8) -> VideoFrame {
    const WIDTH: u32 = 16;
    const HEIGHT: u32 = 16;
    const Y_STRIDE: usize = 24;
    const UV_STRIDE: usize = 12;
    let plane = |value: u8, stride: usize, width: usize, rows: usize| {
        let mut data = vec![0xA5; stride * rows];
        for row in 0..rows {
            data[row * stride..row * stride + width].fill(value);
        }
        data
    };
    let chroma_width = (WIDTH as usize).div_ceil(2);
    let chroma_height = (HEIGHT as usize).div_ceil(2);

    let mut frame = base.clone();
    frame.payload = FramePayload::Yuv420Planar(Yuv420Planes {
        y: plane(luma, Y_STRIDE, WIDTH as usize, HEIGHT as usize),
        u: plane(cb, UV_STRIDE, chroma_width, chroma_height),
        v: plane(cr, UV_STRIDE, chroma_width, chroma_height),
        y_stride: Y_STRIDE,
        uv_stride: UV_STRIDE,
    });
    frame.width = WIDTH;
    frame.height = HEIGHT;
    frame
}

fn poster() -> VideoFrame {
    VideoClip::from_bytes(FIXTURE)
        .expect("load the fixture")
        .poster_frame()
        .expect("decode the fixture's first frame")
}

fn channels_match(got: &[u8], want: &[u8]) -> bool {
    got.iter()
        .zip(want)
        .all(|(a, b)| a.abs_diff(*b) <= TOLERANCE)
}

/// A flat frame has no chroma edges, so the shader's linear chroma sampling
/// and `to_rgba8`'s nearest-neighbour lookup have to agree exactly. That makes
/// this the case that pins the matrix, the range handling, and the transfer
/// function, with no resampling left to absorb an error.
///
/// Run against both target formats on purpose. One asks the shader to encode
/// and the other asks the hardware to, and the expected bytes are the same
/// either way -- which is what distinguishes a correct pair from a pair whose
/// mistakes cancel on whichever format happened to be under test.
#[test]
#[ignore = "requires a GPU adapter (run with --ignored)"]
fn a_flat_frame_presents_the_colour_the_decoder_would_compute() {
    let Some(gpu) = wgpu_gpu() else {
        eprintln!("no GPU adapter: skipping video presentation readback");
        return;
    };
    let shaders = shader_library();
    let base = poster();

    // Black, white, mid grey, and the three primaries at their limited-range
    // levels: spread enough that a transposed matrix or a dropped offset moves
    // at least one of them well past the tolerance.
    let probes: [(u8, u8, u8); 6] = [
        (16, 128, 128),
        (235, 128, 128),
        (128, 128, 128),
        (82, 90, 240),
        (145, 54, 34),
        (41, 240, 110),
    ];

    for format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb] {
        let mut presenter = Presenter::new(&gpu, &shaders, format);
        for matrix in [ColorMatrix::Bt709, ColorMatrix::Bt601] {
            for range in [ColorRange::Limited, ColorRange::Full] {
                for (luma, cb, cr) in probes {
                    let mut frame = flat_frame(&base, luma, cb, cr);
                    frame.color.matrix = matrix;
                    frame.color.range = range;
                    let expected = frame.to_rgba8().expect("the CPU conversion is the oracle");
                    let actual = presenter.present(&gpu, &frame);
                    assert_eq!(actual.len(), expected.len());
                    for (index, (got, want)) in actual
                        .chunks_exact(4)
                        .zip(expected.chunks_exact(4))
                        .enumerate()
                    {
                        assert!(
                            channels_match(got, want),
                            "{format:?} {matrix:?} {range:?} yuv=({luma},{cb},{cr}) \
                             pixel {index}: presented {got:?}, decoder says {want:?}",
                        );
                    }
                }
            }
        }
    }
}

/// The same comparison over source colour spaces that are not the output's.
///
/// The flat test above covers the canonical profile, where the gamut matrix is
/// the identity and the source curve is the output curve -- so it pins the YUV
/// matrix and nothing after it. Both would still pass with the gamut matrix
/// dropped from the uniform and the transfer parameters ignored, because on
/// that path neither does anything.
///
/// These do something. BT.2020 primaries rotate every channel and gamma 2.8
/// bends the whole ramp, so a shader that reads the wrong uniform offset, or
/// packs a `mat3x3` without WGSL's column padding, or applies the curve with
/// the parameters in the wrong order, moves these pixels and cannot move the
/// ones above.
#[test]
#[ignore = "requires a GPU adapter (run with --ignored)"]
fn a_source_outside_the_output_space_presents_what_the_decoder_would_compute() {
    let Some(gpu) = wgpu_gpu() else {
        eprintln!("no GPU adapter: skipping video presentation readback");
        return;
    };
    let shaders = shader_library();
    let base = poster();

    // Spread across the ramp rather than at its ends: a transfer curve is
    // nearly flat near black and nearly linear near white, so a mid-tone is
    // what separates one curve from another.
    let probes: [(u8, u8, u8); 5] = [
        (16, 128, 128),
        (64, 128, 128),
        (128, 128, 128),
        (200, 128, 128),
        (82, 90, 240),
    ];
    let spaces = [
        (ColorPrimaries::Bt2020, TransferFunction::Srgb),
        (ColorPrimaries::Bt709, TransferFunction::Gamma22),
        (ColorPrimaries::Bt709, TransferFunction::Gamma28),
        (ColorPrimaries::Bt709, TransferFunction::Linear),
        (ColorPrimaries::Bt2020, TransferFunction::Gamma28),
    ];

    for format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb] {
        let mut presenter = Presenter::new(&gpu, &shaders, format);
        for (primaries, transfer) in spaces {
            for (luma, cb, cr) in probes {
                let mut frame = flat_frame(&base, luma, cb, cr);
                frame.color = FrameColor {
                    matrix: ColorMatrix::Bt709,
                    range: ColorRange::Limited,
                    primaries,
                    transfer,
                };
                let expected = frame.to_rgba8().expect("the CPU conversion is the oracle");
                let actual = presenter.present(&gpu, &frame);
                assert_eq!(actual.len(), expected.len());
                for (index, (got, want)) in actual
                    .chunks_exact(4)
                    .zip(expected.chunks_exact(4))
                    .enumerate()
                {
                    assert!(
                        channels_match(got, want),
                        "{format:?} {primaries:?} {transfer:?} yuv=({luma},{cb},{cr}) \
                         pixel {index}: presented {got:?}, decoder says {want:?}",
                    );
                }
            }
        }
    }
}

/// The real decoded frame, which the flat probes cannot stand in for: it has
/// the decoder's own strides, the colour metadata the bitstream signalled, and
/// chroma that actually varies.
///
/// Two passes, because chroma is the one thing the two paths resample
/// differently -- the shader samples the half-resolution planes with linear
/// filtering and `to_rgba8` takes the nearest texel, so they part company at
/// every chroma edge by design. That is smoother, standard, and pinned by the
/// Lane 7 colour contract rather than here.
///
/// So: every pixel of the decoded luma plane is compared with the visible
/// chroma flattened, and the frame as decoded is compared wherever its chroma
/// happens to be locally uniform. The first covers the picture; the second is
/// the only one that reads the decoder's real chroma planes at its real chroma
/// stride.
#[test]
#[ignore = "requires a GPU adapter (run with --ignored)"]
fn the_decoded_fixture_presents_the_pixels_the_decoder_would_compute() {
    let Some(gpu) = wgpu_gpu() else {
        eprintln!("no GPU adapter: skipping video presentation readback");
        return;
    };
    let shaders = shader_library();
    let frame = poster();
    let mut presenter = Presenter::new(&gpu, &shaders, TextureFormat::Rgba8Unorm);

    let flattened = with_flat_chroma(&frame, 100, 160);
    let expected = flattened
        .to_rgba8()
        .expect("the CPU conversion is the oracle");
    let actual = presenter.present(&gpu, &flattened);
    assert_eq!(actual.len(), expected.len());
    for (index, (got, want)) in actual
        .chunks_exact(4)
        .zip(expected.chunks_exact(4))
        .enumerate()
    {
        assert!(
            channels_match(got, want),
            "flattened chroma, pixel {index}: presented {got:?}, decoder says {want:?}",
        );
    }

    let expected = frame.to_rgba8().expect("the CPU conversion is the oracle");
    let actual = presenter.present(&gpu, &frame);
    let planes = planes_of(&frame);
    let mut compared = 0usize;
    for y in 0..frame.height {
        for x in 0..frame.width {
            if !chroma_is_locally_flat(planes, &frame, x, y) {
                continue;
            }
            compared += 1;
            let at = ((y * frame.width + x) * 4) as usize;
            let (got, want) = (&actual[at..at + 4], &expected[at..at + 4]);
            assert!(
                channels_match(got, want),
                "pixel ({x},{y}): presented {got:?}, decoder says {want:?}",
            );
        }
    }
    // A filter that excluded everything would leave the loop above asserting
    // nothing. This fixture's chroma varies over most of the picture and
    // currently leaves 152 pixels of 4096 exactly comparable; the floor is set
    // below that rather than at it, so re-encoding the fixture does not have to
    // reproduce the count to keep the test honest.
    assert!(
        compared >= 100,
        "only {compared} pixels had locally flat chroma; the fixture or the filter changed",
    );
}

/// The same frame with its visible chroma replaced by two constants.
///
/// Only the visible region: the decoder's row padding stays where it lies, so
/// the luma stride still has to be honoured to find the next row and the
/// chroma planes are still the size and shape the decoder produced. Distinct
/// values for Cb and Cr so a swapped pair cannot survive.
fn with_flat_chroma(frame: &VideoFrame, cb: u8, cr: u8) -> VideoFrame {
    let source = planes_of(frame);
    let mut planes = source.clone();
    let chroma_width = frame.width.div_ceil(2) as usize;
    let chroma_height = frame.height.div_ceil(2) as usize;
    for row in 0..chroma_height {
        let at = row * planes.uv_stride;
        planes.u[at..at + chroma_width].fill(cb);
        planes.v[at..at + chroma_width].fill(cr);
    }
    let mut flattened = frame.clone();
    flattened.payload = FramePayload::Yuv420Planar(planes);
    flattened
}

/// Whether every chroma texel a bilinear sample at this pixel could reach
/// carries the value `to_rgba8` would have picked.
///
/// A luma-resolution pixel samples the chroma planes a quarter texel off
/// centre, so the sampler blends two neighbours; where the neighbourhood is
/// uniform that blend is the neighbour's own value and the two paths coincide.
fn chroma_is_locally_flat(planes: &Yuv420Planes, frame: &VideoFrame, x: u32, y: u32) -> bool {
    let width = i64::from(frame.width.div_ceil(2));
    let height = i64::from(frame.height.div_ceil(2));
    let (cx, cy) = (i64::from(x / 2), i64::from(y / 2));
    let at = |plane: &[u8], sx: i64, sy: i64| {
        let sx = sx.clamp(0, width - 1) as usize;
        let sy = sy.clamp(0, height - 1) as usize;
        plane[sy * planes.uv_stride + sx]
    };
    let (u, v) = (at(&planes.u, cx, cy), at(&planes.v, cx, cy));
    (-1..=1).all(|dy| {
        (-1..=1)
            .all(|dx| at(&planes.u, cx + dx, cy + dy) == u && at(&planes.v, cx + dx, cy + dy) == v)
    })
}
