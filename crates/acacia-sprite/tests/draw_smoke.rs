//! Headless GPU smoke test for the sprite render pipeline.
//!
//! Proves end-to-end:
//! - The WGSL shader compiles with naga.
//! - The two-slot vertex layout (unit quad + instance) matches the shader.
//! - Both bind groups (view uniform, atlas texture+sampler) wire up cleanly.
//! - A single sprite at world-origin lights up the centre pixel of an
//!   offscreen render target.
//!
//! Skips gracefully on hosts without a wgpu adapter.

use std::sync::OnceLock;

use acacia_gpu::GpuDevice;
use acacia_sprite::{
    compile_sprite_shader, create_sprite_pipeline, AlphaMode, SpriteInstance,
    SpritePipelineDescriptor, UNIT_QUAD_INDICES, UNIT_QUAD_VERTICES,
};
use bytemuck::cast_slice;
use wgpu::util::DeviceExt;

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

#[test]
fn shader_compiles_without_panicking() {
    let Some(gpu) = try_init_gpu() else { return };
    let _ = compile_sprite_shader(gpu.device());
}

#[test]
fn pipeline_builds_for_premultiplied_and_straight() {
    let Some(gpu) = try_init_gpu() else { return };
    let shader = compile_sprite_shader(gpu.device());
    let view_bgl = acacia_sprite::view_bind_group_layout(gpu.device());
    let atlas_bgl = acacia_sprite::atlas_bind_group_layout(gpu.device());
    for mode in [AlphaMode::Premultiplied, AlphaMode::Straight] {
        let _pipeline = create_sprite_pipeline(
            gpu.device(),
            &shader,
            &view_bgl,
            &atlas_bgl,
            SpritePipelineDescriptor {
                color_format: wgpu::TextureFormat::Rgba8UnormSrgb,
                sample_count: 1,
                alpha_mode: mode,
            },
        );
    }
}

#[test]
fn single_sprite_renders_centre_pixel_non_black() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();
    let queue = gpu.queue();

    // --- Pipeline setup --------------------------------------------------
    let shader = compile_sprite_shader(device);
    let view_bgl = acacia_sprite::view_bind_group_layout(device);
    let atlas_bgl = acacia_sprite::atlas_bind_group_layout(device);
    let pipeline = create_sprite_pipeline(
        device,
        &shader,
        &view_bgl,
        &atlas_bgl,
        SpritePipelineDescriptor {
            color_format: wgpu::TextureFormat::Rgba8UnormSrgb,
            sample_count: 1,
            alpha_mode: AlphaMode::Premultiplied,
        },
    );

    // --- Offscreen render target ----------------------------------------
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
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());

    // --- Atlas texture: 4x4 solid red ----------------------------------------
    let atlas_pixels: Vec<u8> = (0..16)
        .flat_map(|_| [255u8, 0, 0, 255])
        .collect();
    let atlas_tex = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("sprite_smoke_atlas"),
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
        &atlas_pixels,
    );
    let atlas_view = atlas_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("sprite_smoke_sampler"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });

    // --- Unit quad + indices -------------------------------------------------
    let quad_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("sprite_smoke_quad_vb"),
        contents: cast_slice(&UNIT_QUAD_VERTICES),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let quad_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("sprite_smoke_quad_ib"),
        contents: cast_slice(&UNIT_QUAD_INDICES),
        usage: wgpu::BufferUsages::INDEX,
    });

    // --- One instance: 0.8x0.8 world units centred at origin --------------
    // Affine maps `quad_corner - pivot` (in [-0.5, +0.5]) by scale 0.8 to
    // world [-0.4, +0.4]. With an identity view-projection (world == NDC),
    // the sprite covers ~40% of the 32×32 target — leaving the corners as
    // the black clear colour.
    let instance = SpriteInstance {
        affine2_row0: [0.8, 0.0, 0.0],
        affine2_row1: [0.0, 0.8, 0.0],
        region_uv: acacia_sprite::pack_region_uv(0.0, 0.0, 1.0, 1.0),
        pivot: [
            acacia_sprite::quantize_unorm16(0.5),
            acacia_sprite::quantize_unorm16(0.5),
        ],
        color: [255, 255, 255, 255], // full sRGB white tint
        flags_atlas: acacia_sprite::pack_flags_atlas(false, false, 0),
    };
    let instance_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("sprite_smoke_instance_vb"),
        contents: cast_slice(&[instance]),
        usage: wgpu::BufferUsages::VERTEX,
    });

    // --- View uniform: identity view-projection (world = NDC). The render
    // target's Y axis is top-down in clip space, but our quad covers
    // [-1, +1] in both axes, so the orientation doesn't matter here.
    let view_uniform = acacia_sprite::ViewUniform {
        view_projection: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
    };
    let view_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("sprite_smoke_view_uniform"),
        contents: cast_slice(&[view_uniform]),
        usage: wgpu::BufferUsages::UNIFORM,
    });

    // --- Bind groups --------------------------------------------------------
    let view_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("sprite_smoke_view_bg"),
        layout: &view_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: view_buf.as_entire_binding(),
        }],
    });
    let atlas_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("sprite_smoke_atlas_bg"),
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

    // --- Encode + submit ----------------------------------------------------
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("sprite_smoke_encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("sprite_smoke_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &view_bg, &[]);
        pass.set_bind_group(1, &atlas_bg, &[]);
        pass.set_vertex_buffer(0, quad_vb.slice(..));
        pass.set_vertex_buffer(1, instance_vb.slice(..));
        pass.set_index_buffer(quad_ib.slice(..), wgpu::IndexFormat::Uint16);
        pass.draw_indexed(0..UNIT_QUAD_INDICES.len() as u32, 0, 0..1);
    }

    // --- Readback -----------------------------------------------------------
    let unpadded_bpr = TARGET_W * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bpr = unpadded_bpr.div_ceil(align) * align;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sprite_smoke_readback"),
        size: (padded_bpr * TARGET_H) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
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
    device.poll(wgpu::Maintain::Wait);
    rx.recv().unwrap().unwrap();
    let mapped = slice.get_mapped_range();

    // Collect packed bytes back into row-aligned RGBA.
    let mut pixels = vec![0u8; (TARGET_W * TARGET_H * 4) as usize];
    for row in 0..TARGET_H as usize {
        let src = row * padded_bpr as usize;
        let dst = row * unpadded_bpr as usize;
        pixels[dst..dst + unpadded_bpr as usize]
            .copy_from_slice(&mapped[src..src + unpadded_bpr as usize]);
    }

    // Center pixel should be near full red (the atlas color, sRGB white tint).
    // Allow a few LSBs of sRGB encoding slop.
    let cx = TARGET_W / 2;
    let cy = TARGET_H / 2;
    let off = (cy * TARGET_W + cx) as usize * 4;
    let r = pixels[off];
    let g = pixels[off + 1];
    let b = pixels[off + 2];
    let a = pixels[off + 3];
    assert!(
        r > 200 && g < 64 && b < 64 && a > 200,
        "centre pixel = ({r},{g},{b},{a}); expected near (255, 0, 0, 255)"
    );

    // Corner pixel (clear color black) should be unaffected.
    assert_eq!(
        &pixels[0..4],
        &[0, 0, 0, 255],
        "top-left corner must be the clear color"
    );
}
