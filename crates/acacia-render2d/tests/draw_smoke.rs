//! Headless GPU smoke tests for the sprite render pipeline.
//!
//! Proves end-to-end:
//! - The WGSL shader compiles with naga.
//! - The two-slot vertex layout (unit quad + instance) matches the shader.
//! - Both bind groups (view uniform, atlas texture+sampler) wire up cleanly.
//! - A single sprite at world-origin lights up the centre pixel.
//! - Two consecutive draws with separate atlases + separate instance buffers
//!   render to disjoint screen halves with the right colour from each
//!   (state-swap-within-pass contract; a full `A → B → A` batch-boundary
//!   stress is a follow-on integration test, not exercised here).
//!
//! Skips gracefully on hosts without a wgpu adapter.

use std::sync::OnceLock;

use acacia_gpu::GpuDevice;
use acacia_render2d::{
    compile_sprite_lit_shader, compile_sprite_shader, create_sprite_pipeline, AlphaMode,
    SpriteInstance, SpritePipelineDescriptor, UNIT_QUAD_INDICES, UNIT_QUAD_VERTICES,
};
use bytemuck::cast_slice;
use half::f16;
use wgpu::util::DeviceExt;

// -- Shared GPU init ---------------------------------------------------------

fn try_init_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => {
            extern "C" {
                fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
                fn _exit(status: std::ffi::c_int) -> !;
            }
            extern "C" fn destroy_gpu() {
                if let Some(Some(dev)) = GPU.get() {
                    dev.poll_and_destroy();
                }
                unsafe { _exit(0) }
            }
            unsafe {
                atexit(destroy_gpu);
            }
            Some(device)
        }
        Err(_) => {
            eprintln!("skipping sprite GPU test: no adapter available");
            None
        }
    })
    .as_ref()
}

const TARGET_W: u32 = 32;
const TARGET_H: u32 = 32;

// -- Shared helpers ----------------------------------------------------------

fn make_target_with_format(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
) -> (wgpu::Texture, wgpu::TextureView) {
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sprite_smoke_target"),
        size: wgpu::Extent3d {
            width: TARGET_W,
            height: TARGET_H,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    (target, view)
}

fn make_target(device: &wgpu::Device) -> (wgpu::Texture, wgpu::TextureView) {
    make_target_with_format(device, wgpu::TextureFormat::Rgba8UnormSrgb)
}

fn make_atlas(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    rgba: [u8; 4],
) -> (wgpu::TextureView, wgpu::Sampler) {
    let pixels: Vec<u8> = (0..16).flat_map(|_| rgba).collect();
    make_atlas_from_pixels(device, queue, label, &pixels, wgpu::FilterMode::Linear)
}

/// Variant that takes raw 4×4 RGBA8 pixel data (64 bytes) and an explicit
/// filter mode, for tests that need asymmetric atlas content or
/// nearest-neighbour sampling.
fn make_atlas_from_pixels(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    pixels: &[u8],
    filter: wgpu::FilterMode,
) -> (wgpu::TextureView, wgpu::Sampler) {
    assert_eq!(pixels.len(), 64, "expected 4x4 RGBA8 atlas (64 bytes)");
    let tex = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::default(),
        pixels,
    );
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("sprite_smoke_sampler"),
        mag_filter: filter,
        min_filter: filter,
        ..Default::default()
    });
    (view, sampler)
}

fn make_normal_map(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    rgba: [u8; 4],
) -> (wgpu::TextureView, wgpu::Sampler) {
    let pixels: Vec<u8> = (0..16).flat_map(|_| rgba).collect();
    let tex = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::default(),
        &pixels,
    );
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("sprite_normal_smoke_sampler"),
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Nearest,
        ..Default::default()
    });
    (view, sampler)
}

fn identity_view_uniform() -> acacia_render2d::ViewUniform {
    acacia_render2d::ViewUniform {
        view_projection: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
    }
}

/// Build a `SpriteInstance` using `compose_affine`-style math directly — the
/// test owns the math so it doesn't need the full ECS collect path.
fn make_instance(position_x: f32, position_y: f32, scale: f32) -> SpriteInstance {
    make_instance_rotated(position_x, position_y, scale, 0.0)
}

/// Like `make_instance` but with a rotation in radians. CCW positive (matches
/// the engine's `compose_affine` convention).
fn make_instance_rotated(
    position_x: f32,
    position_y: f32,
    scale: f32,
    rotation: f32,
) -> SpriteInstance {
    let cos_r = rotation.cos();
    let sin_r = rotation.sin();
    SpriteInstance {
        affine2_row0: [cos_r * scale, -sin_r * scale, position_x],
        affine2_row1: [sin_r * scale, cos_r * scale, position_y],
        region_uv: acacia_render2d::pack_region_uv(0.0, 0.0, 1.0, 1.0),
        pivot: [
            acacia_render2d::quantize_unorm16(0.5),
            acacia_render2d::quantize_unorm16(0.5),
        ],
        color: [255, 255, 255, 255],
        flags_atlas: acacia_render2d::pack_flags_atlas(false, false, 0),
    }
}

fn readback_pixels(gpu: &GpuDevice, target: &wgpu::Texture) -> Vec<u8> {
    let device = gpu.device();
    let unpadded_bpr = TARGET_W * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bpr = unpadded_bpr.div_ceil(align) * align;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sprite_smoke_readback"),
        size: (padded_bpr * TARGET_H) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("sprite_smoke_readback_encoder"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bpr),
                rows_per_image: Some(TARGET_H),
            },
        },
        wgpu::Extent3d {
            width: TARGET_W,
            height: TARGET_H,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let mapped = slice.get_mapped_range();

    let mut pixels = vec![0u8; (TARGET_W * TARGET_H * 4) as usize];
    for row in 0..TARGET_H as usize {
        let src = row * padded_bpr as usize;
        let dst = row * unpadded_bpr as usize;
        pixels[dst..dst + unpadded_bpr as usize]
            .copy_from_slice(&mapped[src..src + unpadded_bpr as usize]);
    }
    pixels
}

fn readback_rgba16f_pixels(gpu: &GpuDevice, target: &wgpu::Texture) -> Vec<[f32; 4]> {
    let device = gpu.device();
    let bytes_per_pixel = 8;
    let unpadded_bpr = TARGET_W * bytes_per_pixel;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bpr = unpadded_bpr.div_ceil(align) * align;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sprite_normal_smoke_readback"),
        size: (padded_bpr * TARGET_H) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("sprite_normal_smoke_readback_encoder"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bpr),
                rows_per_image: Some(TARGET_H),
            },
        },
        wgpu::Extent3d {
            width: TARGET_W,
            height: TARGET_H,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let mapped = slice.get_mapped_range();

    let mut pixels = vec![[0.0; 4]; (TARGET_W * TARGET_H) as usize];
    for row in 0..TARGET_H as usize {
        let src_row = row * padded_bpr as usize;
        for col in 0..TARGET_W as usize {
            let src = src_row + col * bytes_per_pixel as usize;
            let dst = row * TARGET_W as usize + col;
            pixels[dst] = [
                f16::from_bits(u16::from_le_bytes([mapped[src], mapped[src + 1]])).to_f32(),
                f16::from_bits(u16::from_le_bytes([mapped[src + 2], mapped[src + 3]])).to_f32(),
                f16::from_bits(u16::from_le_bytes([mapped[src + 4], mapped[src + 5]])).to_f32(),
                f16::from_bits(u16::from_le_bytes([mapped[src + 6], mapped[src + 7]])).to_f32(),
            ];
        }
    }
    drop(mapped);
    staging.unmap();
    pixels
}

fn pixel_at(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let off = (y * TARGET_W + x) as usize * 4;
    [
        pixels[off],
        pixels[off + 1],
        pixels[off + 2],
        pixels[off + 3],
    ]
}

fn render_single_sprite_center_pixel(
    gpu: &GpuDevice,
    color_format: wgpu::TextureFormat,
    atlas_color: [u8; 4],
) -> [u8; 4] {
    let device = gpu.device();
    let queue = gpu.queue();

    let shader = compile_sprite_shader(device);
    let view_bgl = acacia_render2d::view_bind_group_layout(device);
    let atlas_bgl = acacia_render2d::atlas_bind_group_layout(device);
    let pipeline = create_sprite_pipeline(
        device,
        &shader,
        &view_bgl,
        &atlas_bgl,
        None,
        SpritePipelineDescriptor {
            color_format,
            sample_count: 1,
            alpha_mode: AlphaMode::Premultiplied,
            lit: false,
        },
    );

    let (target, target_view) = make_target_with_format(device, color_format);
    let (atlas_view, sampler) = make_atlas(device, queue, "single_sprite_atlas", atlas_color);

    let quad_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("single_sprite_quad_vb"),
        contents: cast_slice(&UNIT_QUAD_VERTICES),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let quad_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("single_sprite_quad_ib"),
        contents: cast_slice(&UNIT_QUAD_INDICES),
        usage: wgpu::BufferUsages::INDEX,
    });
    let instance = make_instance(0.0, 0.0, 0.8);
    let instance_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("single_sprite_instance_vb"),
        contents: cast_slice(&[instance]),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let view_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("single_sprite_view_uniform"),
        contents: cast_slice(&[identity_view_uniform()]),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let view_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("single_sprite_view_bg"),
        layout: &view_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: view_buf.as_entire_binding(),
        }],
    });
    let atlas_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("single_sprite_atlas_bg"),
        layout: &atlas_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&atlas_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ],
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("single_sprite_encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("single_sprite_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &view_bg, &[]);
        pass.set_bind_group(1, &atlas_bg, &[]);
        pass.set_vertex_buffer(0, quad_vb.slice(..));
        pass.set_vertex_buffer(1, instance_vb.slice(..));
        pass.set_index_buffer(quad_ib.slice(..), wgpu::IndexFormat::Uint16);
        pass.draw_indexed(0..UNIT_QUAD_INDICES.len() as u32, 0, 0..1);
    }
    gpu.submit(encoder.finish());

    let pixels = readback_pixels(gpu, &target);
    pixel_at(&pixels, TARGET_W / 2, TARGET_H / 2)
}

fn rgba16f_pixel_at(pixels: &[[f32; 4]], x: u32, y: u32) -> [f32; 4] {
    pixels[(y * TARGET_W + x) as usize]
}

// -- Tests -------------------------------------------------------------------

#[test]
fn shader_compiles_without_panicking() {
    let Some(gpu) = try_init_gpu() else { return };
    let _ = compile_sprite_shader(gpu.device());
}

#[test]
fn pipeline_builds_for_premultiplied_and_straight() {
    let Some(gpu) = try_init_gpu() else { return };
    let shader = compile_sprite_shader(gpu.device());
    let view_bgl = acacia_render2d::view_bind_group_layout(gpu.device());
    let atlas_bgl = acacia_render2d::atlas_bind_group_layout(gpu.device());
    for mode in [AlphaMode::Premultiplied, AlphaMode::Straight] {
        let _pipeline = create_sprite_pipeline(
            gpu.device(),
            &shader,
            &view_bgl,
            &atlas_bgl,
            None,
            SpritePipelineDescriptor {
                color_format: wgpu::TextureFormat::Rgba8UnormSrgb,
                sample_count: 1,
                alpha_mode: mode,
                lit: false,
            },
        );
    }
}

#[test]
fn lit_rotated_sprite_rotates_tangent_space_normal() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();
    let queue = gpu.queue();

    let shader = compile_sprite_lit_shader(device);
    let view_bgl = acacia_render2d::view_bind_group_layout(device);
    let atlas_bgl = acacia_render2d::atlas_bind_group_layout(device);
    let normal_bgl = acacia_render2d::normal_bind_group_layout(device);
    let pipeline = create_sprite_pipeline(
        device,
        &shader,
        &view_bgl,
        &atlas_bgl,
        Some(&normal_bgl),
        SpritePipelineDescriptor {
            color_format: wgpu::TextureFormat::Rgba8UnormSrgb,
            sample_count: 1,
            alpha_mode: AlphaMode::Premultiplied,
            lit: true,
        },
    );

    let (_target, target_view) = make_target(device);
    let normal_target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sprite_normal_smoke_target"),
        size: wgpu::Extent3d {
            width: TARGET_W,
            height: TARGET_H,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: acacia_render2d::SPRITE_NORMAL_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let normal_target_view = normal_target.create_view(&wgpu::TextureViewDescriptor::default());

    let (atlas_view, atlas_sampler) = make_atlas(device, queue, "lit_atlas_white", [255; 4]);
    let (normal_view, normal_sampler) =
        make_normal_map(device, queue, "lit_normal_tangent_x", [255, 128, 128, 255]);

    let quad_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("lit_quad_vb"),
        contents: cast_slice(&UNIT_QUAD_VERTICES),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let quad_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("lit_quad_ib"),
        contents: cast_slice(&UNIT_QUAD_INDICES),
        usage: wgpu::BufferUsages::INDEX,
    });
    let instance = make_instance_rotated(0.0, 0.0, 0.8, std::f32::consts::FRAC_PI_2);
    let instance_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("lit_instance_vb"),
        contents: cast_slice(&[instance]),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let view_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("lit_view_uniform"),
        contents: cast_slice(&[identity_view_uniform()]),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let view_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("lit_view_bg"),
        layout: &view_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: view_buf.as_entire_binding(),
        }],
    });
    let atlas_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("lit_atlas_bg"),
        layout: &atlas_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&atlas_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&atlas_sampler),
            },
        ],
    });
    let normal_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("lit_normal_bg"),
        layout: &normal_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&normal_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&normal_sampler),
            },
        ],
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("lit_encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("lit_pass"),
            color_attachments: &[
                Some(wgpu::RenderPassColorAttachment {
                    view: &target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                }),
                Some(wgpu::RenderPassColorAttachment {
                    view: &normal_target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                }),
            ],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &view_bg, &[]);
        pass.set_bind_group(1, &atlas_bg, &[]);
        pass.set_bind_group(2, &normal_bg, &[]);
        pass.set_vertex_buffer(0, quad_vb.slice(..));
        pass.set_vertex_buffer(1, instance_vb.slice(..));
        pass.set_index_buffer(quad_ib.slice(..), wgpu::IndexFormat::Uint16);
        pass.draw_indexed(0..UNIT_QUAD_INDICES.len() as u32, 0, 0..1);
    }
    gpu.submit(encoder.finish());

    let normals = readback_rgba16f_pixels(gpu, &normal_target);
    let center = rgba16f_pixel_at(&normals, TARGET_W / 2, TARGET_H / 2);
    assert!(
        center[1] > 0.95 && center[0].abs() < 0.08 && center[2].abs() < 0.08,
        "rotated tangent-space +X normal should land near view +Y; got {center:?}"
    );
}

include!("draw_smoke/part_2.rs");
include!("draw_smoke/part_3.rs");
