use std::mem::ManuallyDrop;
use std::sync::OnceLock;

use acacia_ecs::World;
use acacia_gpu::{
    read_texture_rgba8, BindGroupStore, BufferPool, BufferStore, GpuDevice, PipelineCache,
    SamplerCache, TextureDescriptor, TextureDimension, TextureHandle, TexturePool, TextureStore,
};
use acacia_render::{
    CurrentRenderView, ImmediateDepthFeature, ImmediateDrawGpu, ImmediateDrawQueue,
    ImmediateOverlayFeature, RenderFeature, RenderGraph, RenderTargetSettings, RenderViewSpace,
};
use glam::{Mat4, Quat};

const WIDTH: u32 = 64;
const HEIGHT: u32 = 64;

fn try_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<ManuallyDrop<GpuDevice>>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(gpu) => Some(ManuallyDrop::new(gpu)),
        Err(_) => {
            eprintln!("skipping immediate draw GPU test: no adapter available");
            None
        }
    })
    .as_ref()
    .map(|gpu| &**gpu)
}

fn texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    label: &str,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> TextureHandle {
    textures.create(
        gpu,
        &TextureDescriptor {
            label,
            size: wgpu::Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            format,
            usage,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    )
}

fn fullscreen_quad(queue: &mut ImmediateDrawQueue, overlay: bool) {
    let triangles = [
        ([-1.0, -1.0, 0.5], [1.0, -1.0, 0.5], [1.0, 1.0, 0.5]),
        ([-1.0, -1.0, 0.5], [1.0, 1.0, 0.5], [-1.0, 1.0, 0.5]),
    ];
    for (a, b, c) in triangles {
        if overlay {
            queue.push_overlay_triangle(a, b, c, [1.0, 0.0, 0.0, 1.0]);
        } else {
            queue.push_triangle(a, b, c, [1.0, 0.0, 0.0, 1.0]);
        }
    }
}

fn write_split_depth(gpu: &GpuDevice, textures: &TextureStore, depth: TextureHandle) {
    let shader = gpu
        .device()
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("immediate_test_split_depth_shader"),
            source: wgpu::ShaderSource::Wgsl(
                r#"
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let positions = array<vec2<f32>, 6>(
        vec2<f32>(0.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    return vec4<f32>(positions[index], 0.75, 1.0);
}
"#
                .into(),
            ),
        });
    let layout = gpu
        .device()
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("immediate_test_split_depth_layout"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });
    let pipeline = gpu
        .device()
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("immediate_test_split_depth_pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: None,
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("immediate_test_split_depth_encoder"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("immediate_test_split_depth_pass"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: textures.view(depth).unwrap(),
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.25),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.draw(0..6, 0..1);
    }
    gpu.submit(encoder.finish());
}

fn execute(graph: &mut RenderGraph, gpu: &GpuDevice, textures: &mut TextureStore, world: &World) {
    let mut texture_pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let mut buffers = BufferStore::new();
    graph
        .execute_with_world(
            gpu,
            &mut texture_pool,
            &mut buffer_pool,
            textures,
            &mut buffers,
            &PipelineCache::new(),
            &BindGroupStore::new(),
            &SamplerCache::new(),
            world,
        )
        .expect("immediate draw graph should execute");
}

fn pixel(data: &[u8], x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * WIDTH + x) * 4) as usize;
    data[offset..offset + 4].try_into().unwrap()
}

#[test]
fn depth_and_overlay_layers_render_with_expected_occlusion_on_real_adapter() {
    let Some(gpu) = try_gpu() else { return };
    let mut textures = TextureStore::new();
    let color = texture(
        gpu,
        &mut textures,
        "immediate_color",
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );
    let depth = texture(
        gpu,
        &mut textures,
        "immediate_depth",
        wgpu::TextureFormat::Depth32Float,
        wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    write_split_depth(gpu, &textures, depth);

    let mut world = World::new();
    world.insert_resource(ImmediateDrawGpu::new(gpu));
    world.insert_resource(CurrentRenderView {
        entity: None,
        space: RenderViewSpace::World3D,
        view_projection: Mat4::IDENTITY,
        camera_rotation: Quat::IDENTITY,
        target_texture: None,
    });
    world.insert_resource(RenderTargetSettings {
        hdr_format: wgpu::TextureFormat::Rgba8Unorm,
        depth_format: wgpu::TextureFormat::Depth32Float,
        ..Default::default()
    });
    let mut queue = ImmediateDrawQueue::new();
    fullscreen_quad(&mut queue, false);
    world.insert_resource(queue);

    let mut depth_graph = RenderGraph::new(WIDTH, HEIGHT);
    depth_graph.set_clear_color(wgpu::Color::BLACK);
    depth_graph.import_texture("hdr", color);
    depth_graph.import_texture("depth", depth);
    depth_graph.add_pass("clear", |builder| builder.write_to_cleared("hdr"));
    ImmediateDepthFeature.build(&mut depth_graph, &world);
    depth_graph.set_output("hdr");
    execute(&mut depth_graph, gpu, &mut textures, &world);

    let depth_pixels = read_texture_rgba8(gpu, textures.texture(color).unwrap(), WIDTH, HEIGHT);
    assert_eq!(pixel(&depth_pixels, WIDTH / 4, HEIGHT / 2), [0, 0, 0, 255]);
    assert_eq!(
        pixel(&depth_pixels, WIDTH * 3 / 4, HEIGHT / 2),
        [255, 0, 0, 255]
    );

    {
        let queue = world.resource_mut::<ImmediateDrawQueue>();
        queue.clear();
        fullscreen_quad(queue, true);
        queue.push_overlay_line([-0.8, 0.0, 0.5], [0.8, 0.0, 0.5], [0.0, 0.0, 1.0, 1.0]);
    }
    let mut overlay_graph = RenderGraph::new(WIDTH, HEIGHT);
    overlay_graph.set_clear_color(wgpu::Color::BLACK);
    overlay_graph.import_texture("swapchain", color);
    overlay_graph.add_pass("composite", |builder| builder.write_to_cleared("swapchain"));
    ImmediateOverlayFeature.build(&mut overlay_graph, &world);
    overlay_graph.set_output("swapchain");
    execute(&mut overlay_graph, gpu, &mut textures, &world);

    let overlay_pixels = read_texture_rgba8(gpu, textures.texture(color).unwrap(), WIDTH, HEIGHT);
    assert_eq!(
        pixel(&overlay_pixels, WIDTH / 4, HEIGHT / 4),
        [255, 0, 0, 255]
    );
    let center_rows = [
        pixel(&overlay_pixels, WIDTH / 2, HEIGHT / 2 - 1),
        pixel(&overlay_pixels, WIDTH / 2, HEIGHT / 2),
    ];
    assert!(center_rows.contains(&[0, 0, 255, 255]));
}

#[test]
fn overlay_skips_non_blendable_target_on_real_adapter() {
    let Some(gpu) = try_gpu() else { return };
    let format = wgpu::TextureFormat::R32Uint;
    if !gpu
        .adapter()
        .get_texture_format_features(format)
        .allowed_usages
        .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
    {
        return;
    }
    let mut textures = TextureStore::new();
    let output = texture(
        gpu,
        &mut textures,
        "immediate_integer_target",
        format,
        wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    let mut world = World::new();
    world.insert_resource(ImmediateDrawGpu::new(gpu));
    world.insert_resource(CurrentRenderView {
        entity: None,
        space: RenderViewSpace::World3D,
        view_projection: Mat4::IDENTITY,
        camera_rotation: Quat::IDENTITY,
        target_texture: None,
    });
    let mut queue = ImmediateDrawQueue::new();
    fullscreen_quad(&mut queue, true);
    world.insert_resource(queue);

    let mut graph = RenderGraph::new(WIDTH, HEIGHT);
    graph.import_texture("swapchain", output);
    graph.add_pass("clear", |builder| builder.write_to_cleared("swapchain"));
    ImmediateOverlayFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    execute(&mut graph, gpu, &mut textures, &world);
}
