//! The fog consumer reads the same persistent array layout as surface lighting.
//! Opposite depths in unused layers make a wrong layer observably wrong.
use super::*;
use acacia_gpu::api::{
    CommandEncoderDescriptor, LoadOp, Operations, RenderPassDepthStencilAttachment,
    RenderPassDescriptor, StoreOp, TextureViewDescriptor, TextureViewDimension,
};
use acacia_gpu::{BufferStore, Extent3d, TextureDimension, TextureHandle, TextureUsages};
use acacia_light3d::shadow::{ShadowBuffer, ShadowUniformBuffer};
use bytemuck::Zeroable;

struct ShadowMaps {
    cascades: TextureHandle,
    points: TextureHandle,
    spots: TextureHandle,
    clustered: bool,
}
impl Resource for ShadowMaps {}

pub(super) fn build(graph: &mut RenderGraph, world: &World) {
    let Some(maps) = world.get_resource::<ShadowMaps>() else {
        return;
    };
    graph.import_texture("shadow_cascades", maps.cascades);
    graph.import_texture("shadow_point_cubes", maps.points);
    graph.import_texture("shadow_spot_array", maps.spots);
    if !maps.clustered {
        return;
    }
    let params = [
        SIZE,
        1,
        1,
        1,
        1,
        1,
        SIZE,
        SIZE,
        NEAR.to_bits(),
        FAR.to_bits(),
        0,
        0,
    ];
    for (name, words) in [
        ("light_cluster_params", params.to_vec()),
        ("light_clusters", vec![0, 1, 0, 0]),
        ("light_cluster_indices", vec![0]),
    ] {
        let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        graph.add_compute_pass(name, |b| {
            b.write_buffer(
                name,
                BufferUsages::STORAGE | BufferUsages::COPY_DST,
                bytes.len() as u64,
            );
            b.set_compute_execute(move |ctx, res| {
                let id = res.resource_names[name];
                let handle = res.allocations.buffer_handle(id).unwrap();
                ctx.write_buffer(res.buffers.get(handle).unwrap(), 0, &bytes);
            });
        });
    }
}

fn depth_array(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    layers: u32,
    selected: std::ops::Range<u32>,
    depth: f32,
) -> TextureHandle {
    let handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "fog_shadow_array",
            size: Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: layers,
            },
            format: TextureFormat::Depth32Float,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );
    let texture = textures.texture(handle).unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("fog_shadow_array_fill"),
    });
    for layer in 0..layers {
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
                    load: LoadOp::Clear(if selected.contains(&layer) {
                        depth
                    } else {
                        1.0 - depth
                    }),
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

fn shadowed_fog(
    gpu: &GpuDevice,
    shaders: &Arc<ShaderLibrary>,
    samples: u32,
    kind: u32,
    clustered: bool,
    depth: f32,
) -> f32 {
    let mut light = if kind == 0 { SUN } else { LAMP };
    light[1][3] = kind as f32;
    // Point cube 1 occupies slots 6..12; spot slot 12 names array layer 1.
    let slot = if kind == 2 { 12 } else { 6 };
    light[3] = [0.9, 0.7, slot as f32, if kind == 1 { 6.0 } else { 1.0 }];
    let scene = FogScene {
        color: Vec3::ZERO,
        left_depth: 30.0,
        right_depth: 30.0,
        light,
    };
    let (mut app, pixels) = fog_app(gpu, shaders, samples, scene, fog());
    let maps = {
        let textures = app.world.resource_mut::<TextureStore>();
        ShadowMaps {
            cascades: depth_array(gpu, textures, 2, 1..2, depth),
            points: depth_array(gpu, textures, 12, 6..12, depth),
            spots: depth_array(gpu, textures, 2, 1..2, depth),
            clustered,
        }
    };
    app.add_resource(maps);
    let mut uniforms = ShadowBuffer::zeroed();
    uniforms.local_shadow_count = 13;
    uniforms.cascade_count = 2;
    uniforms.use_cascade_array = 1;
    uniforms.split_depths = [0.0, FAR, FAR, FAR];
    // Every tested froxel projects inside the spot/cascade map at depth 0.5.
    // The point path must instead reconstruct perspective depth from the light.
    let projection = glam::Mat4::from_cols(
        Vec4::ZERO,
        Vec4::ZERO,
        Vec4::ZERO,
        Vec4::new(0.0, 0.0, 0.5, 1.0),
    )
    .to_cols_array_2d();
    uniforms.light_vp = [projection; 4];
    uniforms.local_light_vp[12] = projection;
    uniforms.local_uv_rects[12] = [1.0, 0.0, 0.0, 0.0];
    let buffer = app.world.resource_mut::<BufferStore>().create_init(
        gpu,
        "fog_shadow_uniforms",
        bytemuck::bytes_of(&uniforms),
        BufferUsages::UNIFORM,
    );
    app.add_resource(ShadowUniformBuffer { buffer });
    let pixels = run_frame(gpu, &mut app, &pixels);
    pixels.iter().map(|pixel| pixel[2]).sum::<f32>() / pixels.len() as f32
}

#[test]
fn fog_samples_persistent_shadow_arrays_and_the_selected_layers() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    for samples in [1, 4] {
        for clustered in [false, true] {
            for kind in [1, 2, 0] {
                let lit = shadowed_fog(&gpu, &shaders, samples, kind, clustered, 1.0);
                let dark = shadowed_fog(&gpu, &shaders, samples, kind, clustered, 0.0);
                assert!(
                    lit > 0.005,
                    "kind={kind}, clustered={clustered}, samples={samples}: no light {lit}"
                );
                assert!(
                    dark < lit * 0.1,
                    "kind={kind}, clustered={clustered}, samples={samples}: shadow {dark} versus lit {lit}"
                );
            }
        }
    }
}
