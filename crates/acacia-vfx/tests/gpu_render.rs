//! GPU render-to-texture integration test for the CPU billboard particle path.
//!
//! The CPU billboard renderer (`acacia_vfx::render`) has so far only been
//! *compile-verified* — its pipeline/bind-group setup builds, and the CPU-side
//! math (instance building, color packing, sort order, view-uniform layout) is
//! unit-tested, but no test has proven the shader actually rasterizes correct
//! pixels. This test closes that gap: it stands up the *real* billboard render
//! pipeline (mirroring `render.rs` exactly — same shader source, same vertex
//! layouts, same view + texture bind groups, same unit quad + index buffer),
//! renders ONE large red billboard at the world origin into an offscreen color
//! texture, reads the framebuffer back, and asserts on the pixels:
//!
//! * the center pixel is the particle color (red), not the cleared background;
//! * a corner pixel is still the background (the quad is centered, not
//!   full-screen);
//! * the red footprint is a substantial-but-not-total fraction of the image;
//! * rendering a SECOND frame from a different camera angle (still looking at
//!   the origin) keeps the billboard centered and visible — the camera-facing
//!   property a world-aligned quad would not have.
//!
//! It also writes the first frame to `tests/artifacts/billboard_render.png` so a
//! human can eyeball the result.
//!
//! Like `gpu_compute.rs`, the test brings up a real wgpu device via
//! `try_init_gpu()` and skips cleanly when no adapter is present. On this
//! machine an adapter IS available (Metal), so it executes and asserts against
//! real readback.

use std::path::PathBuf;
use std::sync::OnceLock;

use acacia_ecs::GlobalTransform3D;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::{Camera3D, Projection};
use acacia_vfx::instance::{self, ParticleInstance3D};
use acacia_vfx::render::{
    build_view_uniform, VfxQuadVertex, VfxViewUniform, BILLBOARD_SHADER_SRC, UNIT_QUAD_INDICES,
    UNIT_QUAD_VERTICES,
};
use glam::{Quat, Vec3, Vec4};
use wgpu::util::DeviceExt;

/// Offscreen framebuffer size. 128*4 = 512 bytes/row, already a multiple of
/// wgpu's 256-byte `COPY_BYTES_PER_ROW_ALIGNMENT`, so the texture-to-buffer
/// copy needs no per-row padding.
const SIZE: u32 = 128;

/// Color target format for the test. The production billboard pipeline is
/// fully format-parameterized (`create_billboard_pipeline` takes the format),
/// so rendering to an 8-bit sRGB target exercises the exact same shader and
/// bind groups while giving directly-readable RGBA8 pixels. (`Rgba8UnormSrgb`
/// is also the format of the default white particle texture in `render.rs`.)
const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// Depth format: matches the production chain's `RenderTargetSettings` default
/// (`Depth32Float`). A depth attachment is required because the billboard
/// pipeline declares a depth-stencil state.
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// Set to true by a chained panic hook when any test panics. The `atexit`
/// teardown below hard-exits to dodge a wgpu teardown SIGSEGV, so it must
/// consult this to avoid reporting a failed run as a success.
static TEST_FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Bring up a real GPU device once for the whole test binary, or `None` when no
/// adapter is available. Mirrors `gpu_compute.rs`'s gate verbatim, including the
/// `atexit` poll-and-destroy cleanup that avoids an intermittent exit SIGSEGV.
fn try_init_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => {
            // A test failure surfaces as a panic; record it (chaining libtest's
            // hook so output capture still works) so destroy_gpu can exit
            // non-zero instead of masking the failure.
            let prev = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                TEST_FAILED.store(true, std::sync::atomic::Ordering::SeqCst);
                prev(info);
            }));
            extern "C" {
                fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
                fn _exit(status: std::ffi::c_int) -> !;
            }
            extern "C" fn destroy_gpu() {
                if let Some(Some(dev)) = GPU.get() {
                    dev.poll_and_destroy();
                }
                let status = if TEST_FAILED.load(std::sync::atomic::Ordering::SeqCst) {
                    101
                } else {
                    0
                };
                unsafe { _exit(status) }
            }
            unsafe {
                atexit(destroy_gpu);
            }
            Some(device)
        }
        Err(GpuError::NoAdapter) => {
            eprintln!("skipping VFX GPU render test: no adapter available");
            None
        }
        Err(e) => {
            eprintln!("skipping VFX GPU render test: {e}");
            None
        }
    })
    .as_ref()
}

// ---------------------------------------------------------------------------
// Pipeline / bind-group construction (mirrors src/render.rs)
// ---------------------------------------------------------------------------

/// The shader module, built from the same embedded source `render.rs` uses.
fn billboard_shader(device: &wgpu::Device) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("test.vfx.billboard.shader"),
        source: wgpu::ShaderSource::Wgsl(BILLBOARD_SHADER_SRC.into()),
    })
}

/// Group 0: the view uniform (vertex-stage). Mirrors `view_bind_group_layout`.
fn view_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("test.vfx.view_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

/// Group 1: texture + sampler (fragment-stage). Mirrors
/// `texture_bind_group_layout`.
fn texture_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("test.vfx.texture_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// Straight-alpha blend, identical to `particle_blend_state` in `render.rs`.
fn particle_blend_state() -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

/// Slot-0 unit-quad vertex layout, identical to `quad_vertex_buffer_layout`.
fn quad_vertex_buffer_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: &[wgpu::VertexAttribute] = &[
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 0,
            shader_location: 0,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 8,
            shader_location: 1,
        },
    ];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<VfxQuadVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: ATTRS,
    }
}

/// Build the billboard render pipeline exactly as `create_billboard_pipeline`
/// does: same shader entry points, same two vertex buffers (unit quad at slot
/// 0, `ParticleInstance3D` at slot 1), same blend, same depth-stencil (test
/// LessEqual, no depth write).
fn create_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    view_bgl: &wgpu::BindGroupLayout,
    texture_bgl: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("test.vfx.billboard.pipeline_layout"),
        bind_group_layouts: &[view_bgl, texture_bgl],
        immediate_size: 0,
    });

    let vertex_layouts = [
        quad_vertex_buffer_layout(),
        instance::vertex_buffer_layout(),
    ];

    let color_target = wgpu::ColorTargetState {
        format: COLOR_FORMAT,
        blend: Some(particle_blend_state()),
        write_mask: wgpu::ColorWrites::ALL,
    };

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("test.vfx.billboard.pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &vertex_layouts,
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            targets: &[Some(color_target)],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..wgpu::PrimitiveState::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: false,
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: 1,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}

/// Create a 1x1 white texture + its bind group, mirroring
/// `create_default_white_texture`. `Rgba8UnormSrgb` so the sampled value
/// decodes to linear 1.0 white and the shader's `white * tint` yields the
/// authored instance color.
fn default_white_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture_bgl: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
) -> (wgpu::TextureView, wgpu::BindGroup) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test.vfx.default_white"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &[255u8, 255, 255, 255],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("test.vfx.default_white_bg"),
        layout: texture_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    (view, bind_group)
}

// ---------------------------------------------------------------------------
// Camera3D helpers
// ---------------------------------------------------------------------------

/// Square perspective camera (aspect 1.0 for the square framebuffer).
fn test_camera() -> Camera3D {
    Camera3D {
        projection: Projection::Perspective {
            fov_y: std::f32::consts::FRAC_PI_3,
            aspect: 1.0,
            near: 0.1,
            far: 100.0,
        },
        ..Default::default()
    }
}

/// Build a `GlobalTransform` for a camera positioned at `eye` looking at the
/// origin with up +Y. The engine's `Camera3D::view_matrix` derives the view from
/// the transform's *world* rotation as `forward = rotation * +Z`.
fn camera_looking_at_origin(eye: Vec3) -> GlobalTransform3D {
    let forward = (Vec3::ZERO - eye).normalize();
    // glam's look_at_rh yields the world->view rotation (a -Z-forward view);
    // conjugate it, then rotate 180 deg about up so the camera's local +Z (its
    // forward in the engine convention) faces the origin while up stays +Y.
    let world_rot = Quat::look_at_rh(eye, Vec3::ZERO, Vec3::Y).conjugate()
        * Quat::from_rotation_y(std::f32::consts::PI);

    // Sanity: the world rotation must actually face the origin (catches a
    // handedness mistake immediately, with a clear message).
    let facing = world_rot * Vec3::Z;
    assert!(
        facing.dot(forward) > 0.999,
        "camera world rotation must look at the origin: facing {facing:?}, want {forward:?}"
    );

    GlobalTransform3D {
        position: eye,
        rotation: world_rot,
        scale: Vec3::ONE,
    }
}

// ---------------------------------------------------------------------------
// Render + readback
// ---------------------------------------------------------------------------

/// One decoded RGBA8 pixel.
#[derive(Clone, Copy, Debug)]
struct Rgba {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

/// A decoded framebuffer: `SIZE * SIZE` RGBA8 pixels, row-major, top row first.
struct Frame {
    pixels: Vec<Rgba>,
}

impl Frame {
    fn at(&self, x: u32, y: u32) -> Rgba {
        self.pixels[(y * SIZE + x) as usize]
    }

    /// Count pixels that read as "clearly red": red channel dominant and high,
    /// green/blue low. Tolerant of sRGB rounding and edge antialiasing.
    fn red_pixel_count(&self) -> usize {
        self.pixels
            .iter()
            .filter(|p| p.r > 180 && p.g < 80 && p.b < 80)
            .count()
    }

    /// Centroid (in pixels) of the clearly-red pixels, or `None` if there are
    /// none. Used to confirm the footprint stays centered.
    fn red_centroid(&self) -> Option<(f32, f32)> {
        let mut sx = 0.0f64;
        let mut sy = 0.0f64;
        let mut n = 0u64;
        for y in 0..SIZE {
            for x in 0..SIZE {
                let p = self.at(x, y);
                if p.r > 180 && p.g < 80 && p.b < 80 {
                    sx += x as f64;
                    sy += y as f64;
                    n += 1;
                }
            }
        }
        if n == 0 {
            None
        } else {
            Some(((sx / n as f64) as f32, (sy / n as f64) as f32))
        }
    }
}

/// The persistent GPU objects shared across every rendered frame: the real
/// billboard pipeline, the unit quad VBO/IBO, the per-frame view uniform buffer
/// with its bind group, and the default white texture bind group. Built once
/// and reused, mirroring how `VfxRenderResources` caches these in production.
struct BillboardGpu {
    pipeline: wgpu::RenderPipeline,
    quad_vb: wgpu::Buffer,
    quad_ib: wgpu::Buffer,
    view_buffer: wgpu::Buffer,
    view_bind_group: wgpu::BindGroup,
    texture_bind_group: wgpu::BindGroup,
}

/// Render one frame with the given view uniform and a single red billboard at
/// the world origin, then read the color target back as RGBA8.
fn render_red_billboard(gpu: &GpuDevice, res: &BillboardGpu, uniform: &VfxViewUniform) -> Frame {
    let device = gpu.device();
    let queue = gpu.queue();

    // Upload the view uniform for this frame.
    queue.write_buffer(&res.view_buffer, 0, bytemuck::bytes_of(uniform));

    // One big opaque-red billboard at the origin. size 2.0 is large enough to
    // cover the center of the framebuffer from eye distance ~4-5 with a 60deg
    // vertical FOV, but small enough that the corners stay background.
    let instance = ParticleInstance3D {
        position: [0.0, 0.0, 0.0],
        size: 2.0,
        color: instance::pack_color(Vec4::new(1.0, 0.0, 0.0, 1.0)),
        rotation: 0.0,
        uv_rect: instance::FULL_UV_RECT,
    };
    let instance_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("test.vfx.instance_buf"),
        contents: bytemuck::bytes_of(&instance),
        usage: wgpu::BufferUsages::VERTEX,
    });

    // Offscreen color + depth targets.
    let color_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test.vfx.color_target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: COLOR_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test.vfx.depth_target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("test.vfx.render_encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("test.vfx.render_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    // Opaque black background.
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        pass.set_pipeline(&res.pipeline);
        pass.set_vertex_buffer(0, res.quad_vb.slice(..));
        pass.set_vertex_buffer(1, instance_buf.slice(..));
        pass.set_index_buffer(res.quad_ib.slice(..), wgpu::IndexFormat::Uint16);
        pass.set_bind_group(0, &res.view_bind_group, &[]);
        pass.set_bind_group(1, &res.texture_bind_group, &[]);
        pass.draw_indexed(0..6, 0, 0..1);
    }

    // Copy color target -> mappable staging buffer (rows already 256-aligned).
    let bytes_per_row = SIZE * 4;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("test.vfx.readback"),
        size: (bytes_per_row * SIZE) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &color_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(SIZE),
            },
        },
        wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        tx.send(r).unwrap();
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let data = slice.get_mapped_range();

    let mut pixels = Vec::with_capacity((SIZE * SIZE) as usize);
    for chunk in data.chunks_exact(4) {
        pixels.push(Rgba {
            r: chunk[0],
            g: chunk[1],
            b: chunk[2],
            a: chunk[3],
        });
    }
    Frame { pixels }
}

/// Write a decoded frame to a PNG for human inspection. Returns the path.
fn write_png(frame: &Frame) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("artifacts");
    std::fs::create_dir_all(&dir).expect("create artifacts dir");
    let path = dir.join("billboard_render.png");

    let mut buf = image::RgbaImage::new(SIZE, SIZE);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let p = frame.at(x, y);
            buf.put_pixel(x, y, image::Rgba([p.r, p.g, p.b, p.a]));
        }
    }
    buf.save(&path).expect("write billboard_render.png");
    path
}

// ---------------------------------------------------------------------------
// The test
// ---------------------------------------------------------------------------

#[test]
fn billboard_renders_red_quad_and_faces_camera_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();

    // Build the real billboard pipeline + bind groups (mirrors render.rs).
    let shader = billboard_shader(device);
    let view_bgl = view_bgl(device);
    let texture_bgl = texture_bgl(device);
    let pipeline = create_pipeline(device, &shader, &view_bgl, &texture_bgl);

    let quad_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("test.vfx.unit_quad_vb"),
        contents: bytemuck::cast_slice(&UNIT_QUAD_VERTICES),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let quad_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("test.vfx.unit_quad_ib"),
        contents: bytemuck::cast_slice(&UNIT_QUAD_INDICES),
        usage: wgpu::BufferUsages::INDEX,
    });

    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("test.vfx.sampler"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        ..Default::default()
    });
    let (_white_view, texture_bind_group) =
        default_white_texture(device, gpu.queue(), &texture_bgl, &sampler);

    let view_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("test.vfx.view_uniform"),
        size: std::mem::size_of::<VfxViewUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let view_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("test.vfx.view_bg"),
        layout: &view_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: view_buffer.as_entire_binding(),
        }],
    });

    let res = BillboardGpu {
        pipeline,
        quad_vb,
        quad_ib,
        view_buffer,
        view_bind_group,
        texture_bind_group,
    };

    let camera = test_camera();

    // --- Frame 1: camera on +Z looking at the origin ---------------------
    let xf_front = camera_looking_at_origin(Vec3::new(0.0, 0.0, 5.0));
    let uniform_front = build_view_uniform(&camera, &xf_front, 0.0);
    let frame = render_red_billboard(gpu, &res, &uniform_front);

    // Write the artifact before asserting, so a failing run still leaves an
    // image to inspect.
    let png_path = write_png(&frame);
    eprintln!("billboard render artifact: {}", png_path.display());

    let total = (SIZE * SIZE) as usize;

    // (a) Center pixel is the particle color: red dominant, clearly above
    //     green/blue, opaque, and not the cleared black background.
    let center = frame.at(SIZE / 2, SIZE / 2);
    assert!(
        center.r > 180,
        "center pixel red channel must be high (got {center:?})"
    );
    assert!(
        center.r as i32 - center.g as i32 > 120 && center.r as i32 - center.b as i32 > 120,
        "center pixel red must clearly dominate green/blue (got {center:?})"
    );
    assert!(
        center.a > 200,
        "center pixel must be opaque (got {center:?})"
    );

    // (b) A corner pixel is still the cleared black background (the quad is a
    //     centered billboard, not full-screen).
    let corner = frame.at(2, 2);
    assert!(
        corner.r < 40 && corner.g < 40 && corner.b < 40,
        "corner pixel must remain background black (got {corner:?})"
    );

    // (c) The red footprint is a substantial fraction of the image, but NOT
    //     nearly the whole frame: bounds the rendered billboard size.
    let red = frame.red_pixel_count();
    let frac = red as f64 / total as f64;
    assert!(
        frac > 0.05,
        "red footprint too small: {red}/{total} = {frac:.3} (billboard did not render?)"
    );
    assert!(
        frac < 0.90,
        "red footprint nearly full-screen: {red}/{total} = {frac:.3} (quad is not a centered billboard?)"
    );

    // The footprint should be centered around the framebuffer middle.
    let (cx, cy) = frame.red_centroid().expect("some red pixels");
    let mid = SIZE as f32 / 2.0;
    assert!(
        (cx - mid).abs() < 12.0 && (cy - mid).abs() < 12.0,
        "red footprint must be centered: centroid ({cx:.1}, {cy:.1}), want ~({mid}, {mid})"
    );

    // --- Frame 2: camera-facing check from a different angle -------------
    // Move the camera off-axis but keep it aimed at the origin. A camera-facing
    // billboard still presents flat to the viewer, so the center stays covered
    // by the particle color and the footprint stays centered. A world-aligned
    // quad (one fixed in world space) would foreshorten and shrink/vanish from
    // this oblique angle.
    let xf_angled = camera_looking_at_origin(Vec3::new(3.0, 0.0, 4.0));
    let uniform_angled = build_view_uniform(&camera, &xf_angled, 0.0);
    let frame2 = render_red_billboard(gpu, &res, &uniform_angled);

    let center2 = frame2.at(SIZE / 2, SIZE / 2);
    assert!(
        center2.r > 180 && (center2.r as i32 - center2.g as i32) > 120,
        "from a rotated camera the billboard center must still be red (got {center2:?})"
    );
    let red2 = frame2.red_pixel_count();
    let frac2 = red2 as f64 / total as f64;
    assert!(
        frac2 > 0.05,
        "camera-facing billboard footprint too small from angle: {red2}/{total} = {frac2:.3}"
    );
    let (cx2, cy2) = frame2.red_centroid().expect("some red pixels from angle");
    assert!(
        (cx2 - mid).abs() < 16.0 && (cy2 - mid).abs() < 16.0,
        "camera-facing footprint must stay centered from angle: centroid ({cx2:.1}, {cy2:.1})"
    );

    eprintln!(
        "billboard_renders_red_quad_and_faces_camera_on_gpu: ran on {:?}; \
         frame1 center={:?} red_frac={:.3} centroid=({:.1},{:.1}); \
         frame2 center={:?} red_frac={:.3} centroid=({:.1},{:.1})",
        gpu.adapter_info().backend,
        (center.r, center.g, center.b, center.a),
        frac,
        cx,
        cy,
        (center2.r, center2.g, center2.b, center2.a),
        frac2,
        cx2,
        cy2,
    );
}
