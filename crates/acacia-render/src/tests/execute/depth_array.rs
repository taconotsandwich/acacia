//! A pass that draws a window of a depth array starts that window cleared,
//! whatever the array held, and leaves the layers outside it as they were.

use super::*;
use crate::PassBuilder;
use acacia_gpu::api::{
    BufferDescriptor, CommandEncoderDescriptor, LoadOp, Operations,
    RenderPassDepthStencilAttachment, RenderPassDescriptor, StoreOp, TexelCopyBufferInfo,
    TexelCopyTextureInfo, Texture, TextureViewDescriptor, TextureViewDimension,
};
use acacia_gpu::{
    BufferUsages, Extent3d, GpuDevice, TexelCopyBufferLayout, TextureAspect, TextureDimension,
    TextureFormat, TextureHandle, TextureUsages, COPY_BYTES_PER_ROW_ALIGNMENT,
};

const SIZE: u32 = 4;
const LAYERS: u32 = 3;

/// A `SIZE` x `SIZE` depth texture of `layer_count` layers, every texel at 0.5.
fn half_depth_array(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    layer_count: u32,
) -> TextureHandle {
    let handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "depth_array",
            size: Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: layer_count,
            },
            format: TextureFormat::Depth32Float,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );
    let texture = textures.texture(handle).unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("depth_array_fill"),
    });
    for layer in 0..layer_count {
        let view = texture.create_view(&TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2),
            base_array_layer: layer,
            array_layer_count: Some(1),
            ..Default::default()
        });
        encoder.begin_render_pass(&RenderPassDescriptor {
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: &view,
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(0.5),
                    store: StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
    }
    gpu.submit(encoder.finish()).unwrap();
    handle
}

/// The depths of each layer of `texture`, a depth array like the
/// [`half_depth_array`].
fn layer_depths(gpu: &GpuDevice, texture: &Texture, layer_count: u32) -> Vec<Vec<f32>> {
    let row = COPY_BYTES_PER_ROW_ALIGNMENT;
    let staging = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("depth_array_readback"),
            size: u64::from(row * SIZE * layer_count),
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        })
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("depth_array_readback"),
    });
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Default::default(),
            aspect: TextureAspect::DepthOnly,
        },
        TexelCopyBufferInfo {
            buffer: &staging,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(SIZE),
            },
        },
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: layer_count,
        },
    );
    let submission = gpu.submit(encoder.finish()).unwrap();
    let mut layers = Vec::new();
    pollster::block_on(gpu.map_buffer(
        &staging,
        0..staging.size(),
        Some(submission),
        |bytes: &[u8]| {
            for layer in bytes.chunks_exact((row * SIZE) as usize) {
                let texels = layer.chunks_exact(row as usize).flat_map(|texels| {
                    texels[..(SIZE * 4) as usize]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|texel| f32::from_le_bytes(*texel))
                });
                layers.push(texels.collect());
            }
        },
    ))
    .unwrap();
    layers
}

/// The depths of each layer of a [`half_depth_array`] after one pass for
/// each of `layers`, the first writer's and a later writer's, draws nothing
/// into that layer as `write` declares it.
fn drawn_layers(
    gpu: &GpuDevice,
    layers: [u32; 2],
    layer_count: u32,
    write: impl Fn(&mut PassBuilder<'_>, u32),
) -> Vec<Vec<f32>> {
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();
    let handle = half_depth_array(gpu, &mut textures, layer_count);

    let mut graph = RenderGraph::new(SIZE, SIZE);
    graph.import_texture("depth_array", handle);
    graph.set_depth_clear(false);
    for layer in layers {
        graph.add_pass(&format!("layer_{layer}"), |b| {
            write(b, layer);
            b.set_execute(|_ctx, _res| {});
        });
    }
    graph.set_output("depth_array");
    graph
        .execute(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
        )
        .unwrap();
    layer_depths(gpu, textures.texture(handle).unwrap(), layer_count)
}

#[test]
fn each_depth_array_window_a_pass_draws_starts_cleared() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    if !gpu.supports_multiview() {
        return;
    }
    let depths = drawn_layers(&gpu, [0, 1], LAYERS, |b, layer| {
        b.write_depth_array_window(
            "depth_array",
            TextureFormat::Depth32Float,
            SIZE,
            LAYERS,
            layer,
            1,
        );
    });
    let texels = (SIZE * SIZE) as usize;
    assert_eq!(
        depths,
        [1.0, 1.0, 0.5].map(|depth| vec![depth; texels]),
        "the windows clear layers 0 and 1, and layer 2 keeps its 0.5"
    );
}

#[test]
fn a_pass_draws_into_one_layer_of_a_depth_array() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let depths = drawn_layers(&gpu, [0, 2], LAYERS, |b, layer| {
        b.write_depth_array_layer(
            "depth_array",
            TextureFormat::Depth32Float,
            SIZE,
            LAYERS,
            layer,
        );
    });
    let texels = (SIZE * SIZE) as usize;
    assert_eq!(
        depths,
        [1.0, 0.5, 1.0].map(|depth| vec![depth; texels]),
        "the passes clear layers 0 and 2, and layer 1 keeps its 0.5"
    );
}

#[test]
fn a_pass_can_clear_depth_independently_of_dont_clear() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let depths = drawn_layers(&gpu, [0, 0], 1, |builder, _| {
        builder.write_depth("depth_array", TextureFormat::Depth32Float);
        builder.clear_depth_attachment();
    });
    assert_eq!(depths, vec![vec![1.0; (SIZE * SIZE) as usize]]);
}

#[test]
fn an_explicit_depth_read_keeps_contents_despite_a_clear_request() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let depths = drawn_layers(&gpu, [0, 0], 1, |builder, _| {
        builder.read_depth("depth_array");
        builder.write_depth("depth_array", TextureFormat::Depth32Float);
        builder.clear_depth_attachment();
    });
    assert_eq!(depths, vec![vec![0.5; (SIZE * SIZE) as usize]]);
}

#[test]
fn ordinary_scene_depth_writes_keep_dont_clear_contents() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let depths = drawn_layers(&gpu, [0, 0], 1, |builder, _| {
        builder.write_depth("depth_array", TextureFormat::Depth32Float);
    });
    assert_eq!(depths, vec![vec![0.5; (SIZE * SIZE) as usize]]);
}
