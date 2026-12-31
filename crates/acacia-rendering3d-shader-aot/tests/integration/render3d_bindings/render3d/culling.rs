use super::*;

pub mod hiz;
use acacia_ecs::World;
use acacia_material::bindless::{BindlessTextures, MaterialParams};
use acacia_render::engine::RhiRenderGraph;
use acacia_render3d::{
    CULL_SEGMENT_INSTANCES, CulledDraws, DrawIndexedIndirectArgs, InstanceBuffer, InstanceData, MultiBatchArgs,
    MultiBatchCull, gpu_cull::AcaciaGpuCullFeature,
};
use acacia_shader::ShaderVariantCache;
use glam::{Mat4, Vec3};

/// Two batches of the fixture triangle, each with its own segment of the
/// visible list.
const TWO_BATCHES: MultiBatchCull = MultiBatchCull {
    batch_count: 2,
    max_per_batch: CULL_SEGMENT_INSTANCES,
};

/// The fixture triangle shrunk around `x` in batch `batch`.
fn placed(x: f32, batch: u32) -> InstanceData {
    let mut record = geometry::instance(0.0);
    record.model_matrix = (Mat4::from_translation(Vec3::X * x) * Mat4::from_scale(Vec3::splat(0.3))).to_cols_array_2d();
    record.bounds_center[0] = x;
    record.mesh_id = batch;
    record
}

/// One batch keeping instance 1 and culling instance 0 off screen.
fn one_batch() -> InstanceBuffer {
    let mut records = InstanceBuffer::with_capacity(2);
    let mut outside = geometry::instance(0.0);
    outside.model_matrix = Mat4::from_translation(Vec3::X * 8.0).to_cols_array_2d();
    outside.bounds_center[0] = 8.0;
    records.push(outside);
    let mut visible = geometry::instance(0.0);
    visible.material_id = 1;
    records.push(visible);
    records
}

/// Batch 0 keeps a triangle on the left and culls one off screen; batch 1
/// keeps one on the right. A batch drawn from another's segment draws the
/// left triangle twice and leaves the right one out.
fn two_batches() -> InstanceBuffer {
    let mut records = InstanceBuffer::with_capacity(3);
    records.push(placed(-0.5, 0));
    records.push(placed(8.0, 0));
    records.push(placed(0.5, 1));
    records
}

/// The pixel at (`x`, `y`) of a `geometry::SIZE` square RGBA8 image.
fn pixel(pixels: &[u8], x: u32, y: u32) -> &[u8] {
    let offset = ((y * geometry::SIZE + x) * 4) as usize;
    &pixels[offset..offset + 4]
}

pub fn culled_instances_draw_through_the_compact_group(mut fixture: Fixture) {
    let gpu = &fixture.gpu;
    let mut world = World::new();
    world.insert_resource(ShaderVariantCache::new(Arc::clone(&fixture.shaders)));
    world.insert_resource(MultiBatchArgs {
        args: vec![
            DrawIndexedIndirectArgs {
                index_count: 3,
                ..Default::default()
            };
            TWO_BATCHES.batch_count as usize
        ],
    });
    let camera = fixture.init.camera_ub.bind_group;
    let material = fixture.init.default_material_bg;
    let vertices = fixture.vertices;
    let indices = fixture.indices;
    let supports_bindless = fixture.init.unlit_pipeline.builtin().supports_bindless();
    if supports_bindless {
        let mut registry =
            BindlessTextures::new(gpu, fixture.init.unlit_pipeline.bindless_textures_bgl.as_ref().unwrap()).unwrap();
        for (slot, color) in [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0]].into_iter().enumerate() {
            assert!(registry.register(slot as u32, fixture.init.white_fallback_texture, &fixture.textures));
            assert!(registry.register_params(
                slot as u32,
                MaterialParams {
                    base_color: color,
                    ..Default::default()
                }
            ));
        }
        registry
            .rebuild_bind_group(gpu, fixture.textures.view(fixture.init.white_fallback_texture).unwrap())
            .unwrap();
        world.insert_resource(registry);
    }
    world.insert_resource(fixture.init.unlit_pipeline);
    for (bindless, batches) in [(false, None), (true, None), (false, Some(TWO_BATCHES))] {
        if bindless && !supports_bindless {
            eprintln!("bindless pixel case unavailable on {:?}", gpu.backend().id);
            continue;
        }
        world.insert_resource(if batches.is_some() { two_batches() } else { one_batch() });
        let output = fixture.textures.create(
            gpu,
            &acacia_rhi::TextureDescriptor::new(
                acacia_rhi::Extent3d {
                    width: geometry::SIZE,
                    height: geometry::SIZE,
                    depth_or_array_layers: 1,
                },
                acacia_rhi::TextureDimension::D2,
                acacia_rhi::TextureFormat::Rgba8Unorm,
                acacia_rhi::TextureUsages::RENDER_ATTACHMENT | acacia_rhi::TextureUsages::COPY_SRC,
            )
            .with_label("culled_geometry_output"),
        );
        let mut graph = RhiRenderGraph::new(geometry::SIZE, geometry::SIZE);
        graph.import_texture("hdr", output);
        acacia_render::engine::run_feature_passes(
            &AcaciaGpuCullFeature {
                max_instances: batches.map_or(2, |cull: MultiBatchCull| cull.batch_count * cull.max_per_batch),
                hiz_enabled: false,
                multi_batch: batches,
                ..Default::default()
            },
            &mut graph,
            &world,
        );
        graph.add_pass("culled_geometry", |builder| {
            let instances_id = builder.read_buffer("instance_data");
            let visible_id = builder.read_buffer("visible_instances");
            let indirect_id = builder.read_buffer("indirect_args");
            builder.write_color("hdr", acacia_rhi::TextureFormat::Rgba8Unorm);
            builder.write_depth("depth", acacia_rhi::TextureFormat::Depth32Float);
            builder.set_execute_with_world(move |ctx, world, res| {
                let pipeline = world.resource::<acacia_material::UnlitPipelineRes>();
                let resolve = |id| res.buffers.get(res.allocations.buffer_handle(id).unwrap()).unwrap();
                let instances = resolve(instances_id);
                let visible = resolve(visible_id);
                let indirect = resolve(indirect_id);
                let draws = CulledDraws::new(res.gpu, batches);
                let draw = res
                    .gpu
                    .create_bind_group(&api::BindGroupDescriptor {
                        lifetime: acacia_rhi::BindGroupLifetime::Transient,
                        label: Some("culled_draw_group"),
                        layout: &pipeline.gpu_driven_instance_bgl,
                        entries: &[
                            api::BindGroupEntry {
                                binding: 0,
                                resource: instances.as_entire_binding(),
                            },
                            api::BindGroupEntry {
                                binding: 1,
                                resource: instances.as_entire_binding(),
                            },
                            api::BindGroupEntry {
                                binding: 2,
                                resource: draws.visible_binding(visible),
                            },
                        ],
                    })
                    .unwrap();
                if batches.is_none() {
                    // The single-batch cull writes instance_count; the mesh supplies index_count.
                    ctx.write_buffer(indirect, 0, &3u32.to_le_bytes());
                }
                let registry = world.get_resource::<BindlessTextures>();
                let (render_pipeline, material) = if bindless {
                    (
                        pipeline
                            .builtin()
                            .bindless_pipeline()
                            .expect("bindless culling pipeline")
                            .expect("bindless pipeline is supported"),
                        registry.as_deref().unwrap().bind_group().unwrap(),
                    )
                } else {
                    (
                        pipeline
                            .builtin()
                            .gpu_driven_pipeline()
                            .expect("GPU-driven culling pipeline"),
                        res.bind_groups.get_group(material).unwrap(),
                    )
                };
                let pass = ctx.pass();
                pass.set_pipeline(&render_pipeline);
                pass.set_bind_group(0, res.bind_groups.get_group(camera).unwrap(), &[]);
                pass.set_bind_group(1, &pipeline.empty_bg, &[]);
                pass.set_bind_group(3, material, &[]);
                pass.set_vertex_buffer(0, res.buffers.get(vertices).unwrap().slice(..));
                pass.set_index_buffer(
                    res.buffers.get(indices).unwrap().slice(..),
                    acacia_rhi::IndexFormat::Uint32,
                );
                draws.draw(pass, 2, &draw, indirect);
            });
        });
        graph.set_output("hdr");
        graph
            .execute_with_world(
                gpu,
                &mut acacia_gpu::TexturePool::new(),
                &mut acacia_gpu::BufferPool::new(),
                &mut fixture.textures,
                &mut fixture.buffers,
                &acacia_gpu::PipelineCache::new(),
                &fixture.groups,
                &fixture.samplers,
                &world,
            )
            .unwrap();
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            gpu,
            fixture.textures.texture(output).unwrap(),
            geometry::SIZE,
            geometry::SIZE,
        ));
        let middle = geometry::SIZE / 2;
        if batches.is_some() {
            for (side, x) in [("left", geometry::SIZE / 4), ("right", middle + middle / 2)] {
                assert_eq!(
                    pixel(&pixels, x, middle),
                    [255; 4],
                    "each batch draws the instance its own segment keeps: the {side} one"
                );
            }
            continue;
        }
        let expected = if bindless { [0, 255, 0, 255] } else { [255; 4] };
        assert_eq!(
            pixel(&pixels, middle, middle),
            &expected,
            "GPU culling selects instance 1; bindless={bindless}"
        );
    }
}
