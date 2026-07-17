use std::sync::OnceLock;

use acacia_core::Entity;
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::{read_texture_rgba8, GpuDevice};
use acacia_line::{
    LineDrawCommand, LineDrawLists, LineGpuResources, LineMaterialBinding, LineRendererData,
};
use acacia_material::SortKey;
use acacia_render::{Camera3D, Projection};
use glam::Vec3;

const SIZE: u32 = 128;
const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

static TEST_FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn try_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => {
            let previous_hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                TEST_FAILED.store(true, std::sync::atomic::Ordering::SeqCst);
                previous_hook(info);
            }));
            unsafe extern "C" {
                fn atexit(callback: extern "C" fn()) -> std::ffi::c_int;
                fn _exit(status: std::ffi::c_int) -> !;
            }
            extern "C" fn destroy_gpu() {
                if let Some(Some(gpu)) = GPU.get() {
                    gpu.poll_and_destroy();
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
        Err(error) => {
            eprintln!("skipping line GPU render test: {error}");
            None
        }
    })
    .as_ref()
}

fn draw_lists() -> LineDrawLists {
    let entity = Entity::new(1, 0);
    let mut line = LineRendererData {
        start_width: 0.5,
        end_width: 0.5,
        start_color: [1.0, 0.0, 0.0, 1.0],
        end_color: [1.0, 0.0, 0.0, 1.0],
        ..Default::default()
    };
    line.set_positions(&[Vec3::new(-1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)]);
    line.rebuild_mesh(None, Vec3::new(0.0, 0.0, -5.0));

    LineDrawLists {
        transparent: vec![LineDrawCommand {
            entity,
            vertices: line.mesh.vertices,
            indices: line.mesh.indices,
            mesh_generation: line.mesh.generation,
            material: LineMaterialBinding::DefaultUnlitTransparent,
            sort_key: SortKey::encode(128, 0, 0, entity.index()),
            sort_distance_sq: 25.0,
        }],
    }
}

fn color_texture(device: &wgpu::Device) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("acacia.line.test_color"),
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
    })
}

fn depth_texture(device: &wgpu::Device) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("acacia.line.test_depth"),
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
    })
}

#[test]
fn production_line_pipeline_rasterizes_colored_ribbon() {
    let Some(gpu) = try_gpu() else {
        return;
    };
    let camera = Camera3D {
        projection: Projection::Perspective {
            fov_y: std::f32::consts::FRAC_PI_3,
            aspect: 1.0,
            near: 0.1,
            far: 100.0,
        },
        ..Default::default()
    };
    let camera_transform = GlobalTransform3D {
        position: Vec3::new(0.0, 0.0, -5.0),
        ..Default::default()
    };
    let mut resources = LineGpuResources::new(gpu, COLOR_FORMAT, DEPTH_FORMAT, 1);
    resources.upload_draw_lists(gpu, &draw_lists(), &camera, &camera_transform);
    assert_eq!(resources.draw_count(), 1);

    let color = color_texture(gpu.device());
    let depth = depth_texture(gpu.device());
    let color_view = color.create_view(&wgpu::TextureViewDescriptor::default());
    let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("acacia.line.test_encoder"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("acacia.line.test_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &color_view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        resources.render(&mut pass);
    }
    gpu.submit(encoder.finish());

    let pixels = read_texture_rgba8(gpu, &color, SIZE, SIZE);
    let center = ((SIZE / 2 * SIZE + SIZE / 2) * 4) as usize;
    assert!(pixels[center] > 200);
    assert!(pixels[center + 1] < 20);
    assert!(pixels[center + 2] < 20);
    assert_eq!(&pixels[0..3], &[0, 0, 0]);
    let red_pixels = pixels
        .chunks_exact(4)
        .filter(|pixel| pixel[0] > 200 && pixel[1] < 20 && pixel[2] < 20)
        .count();
    assert!(red_pixels > 100);
    assert!(red_pixels < (SIZE * SIZE / 2) as usize);
}
