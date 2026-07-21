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
        bind_group_layouts: &[Some(view_bgl), Some(texture_bgl)],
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
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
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

include!("gpu_render_cases/billboard.rs");
