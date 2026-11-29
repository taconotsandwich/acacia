use super::*;
use acacia_ecs::World;
use acacia_material::bindless::{BindlessTextures, MaterialParams};
use acacia_render::{RenderGraph, feature::RenderFeature};
use acacia_render3d::{InstanceBuffer, gpu_cull::GpuCullFeature};
use acacia_shader::ShaderVariantCache;

pub fn culled_instances_draw_through_the_compact_group(mut fixture: Fixture) {
    let gpu = &fixture.gpu;
    let mut world = World::new();
    world.insert_resource(ShaderVariantCache::new(Arc::clone(&fixture.shaders)));
    let mut records = InstanceBuffer::with_capacity(2);
    let mut outside = geometry::instance(0.0);
    outside.model_matrix = glam::Mat4::from_translation(glam::Vec3::X * 8.0).to_cols_array_2d();
    outside.bounds_center[0] = 8.0;
    records.push(outside);
    let mut visible = geometry::instance(0.0);
    visible.material_id = 1;
    records.push(visible);
    world.insert_resource(records);
    let camera = fixture.init.camera_ub.bind_group;
    let material = fixture.init.default_material_bg;
    let vertices = fixture.vertices;
    let indices = fixture.indices;
    let supports_bindless = fixture.init.unlit_pipeline.supports_bindless();
    if supports_bindless {
        let mut registry = BindlessTextures::new(
            gpu,
            fixture
                .init
                .unlit_pipeline
                .bindless_textures_bgl
                .as_ref()
                .unwrap(),
        )
        .unwrap();
        for (slot, color) in [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0]]
            .into_iter()
            .enumerate()
        {
            assert!(registry.register(
                slot as u32,
                fixture.init.white_fallback_texture,
                &fixture.textures
            ));
            assert!(registry.register_params(
                slot as u32,
                MaterialParams {
                    base_color: color,
                    ..Default::default()
                }
            ));
        }
        registry
            .rebuild_bind_group(
                gpu,
                fixture
                    .textures
                    .view(fixture.init.white_fallback_texture)
                    .unwrap(),
            )
            .unwrap();
        world.insert_resource(registry);
    }
    world.insert_resource(fixture.init.unlit_pipeline);
    for bindless in [false, true] {
        if bindless && !supports_bindless {
            eprintln!("bindless pixel case unavailable on {:?}", gpu.backend().id);
            continue;
        }
        let output = fixture.textures.create(
            gpu,
            &acacia_gpu::TextureDescriptor {
                label: "culled_geometry_output",
                size: api::Extent3d {
                    width: geometry::SIZE,
                    height: geometry::SIZE,
                    depth_or_array_layers: 1,
                },
                format: api::TextureFormat::Rgba8Unorm,
                usage: api::TextureUsages::RENDER_ATTACHMENT | api::TextureUsages::COPY_SRC,
                mip_level_count: 1,
                sample_count: 1,
                dimension: api::TextureDimension::D2,
            },
        );
        let mut graph = RenderGraph::new(geometry::SIZE, geometry::SIZE);
        graph.import_texture("hdr", output);
        GpuCullFeature {
            max_instances: 2,
            hiz_enabled: false,
            ..Default::default()
        }
        .build(&mut graph, &world);
        graph.add_pass("culled_geometry", |builder| {
            builder.read_buffer("instance_data");
            builder.read_buffer("visible_instances");
            builder.read_buffer("indirect_args");
            builder.write_color("hdr", api::TextureFormat::Rgba8Unorm);
            builder.write_depth("depth", api::TextureFormat::Depth32Float);
            builder.set_execute_with_world(move |ctx, world, res| {
                let pipeline = world.resource::<acacia_material::UnlitPipelineRes>();
                let resolve = |name: &str| {
                    let id = res.resource_names[name];
                    res.buffers
                        .get(res.allocations.buffer_handle(id).unwrap())
                        .unwrap()
                };
                let instances = resolve("instance_data");
                let visible = resolve("visible_instances");
                let indirect = resolve("indirect_args");
                let draw = res
                    .gpu
                    .create_bind_group(&api::BindGroupDescriptor {
                        label: Some("culled_draw_group"),
                        layout: &pipeline.gpu_driven_instance_bgl,
                        entries: &[
                            api::BindGroupEntry {
                                binding: 1,
                                resource: instances.as_entire_binding(),
                            },
                            api::BindGroupEntry {
                                binding: 2,
                                resource: visible.as_entire_binding(),
                            },
                        ],
                    })
                    .unwrap();
                // The single-batch cull writes instance_count; the mesh supplies index_count.
                ctx.write_buffer(indirect, 0, &3u32.to_le_bytes());
                let registry = world.get_resource::<BindlessTextures>();
                let (render_pipeline, material) = if bindless {
                    (
                        pipeline
                            .bindless_pipeline()
                            .expect("bindless culling pipeline")
                            .expect("bindless pipeline is supported"),
                        registry.as_deref().unwrap().bind_group().unwrap(),
                    )
                } else {
                    (
                        pipeline
                            .gpu_driven_pipeline()
                            .expect("GPU-driven culling pipeline"),
                        res.bind_groups.get_group(material).unwrap(),
                    )
                };
                let pass = ctx.pass();
                pass.set_pipeline(&render_pipeline);
                pass.set_bind_group(0, res.bind_groups.get_group(camera).unwrap(), &[]);
                pass.set_bind_group(1, &pipeline.empty_bg, &[]);
                pass.set_bind_group(2, &draw, &[]);
                pass.set_bind_group(3, material, &[]);
                pass.set_vertex_buffer(0, res.buffers.get(vertices).unwrap().slice(..));
                pass.set_index_buffer(
                    res.buffers.get(indices).unwrap().slice(..),
                    api::IndexFormat::Uint32,
                );
                pass.draw_indexed_indirect(indirect, 0);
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
        let center = ((geometry::SIZE / 2 * geometry::SIZE + geometry::SIZE / 2) * 4) as usize;
        let expected = if bindless { [0, 255, 0, 255] } else { [255; 4] };
        assert_eq!(
            &pixels[center..center + 4],
            &expected,
            "GPU culling selects instance 1; bindless={bindless}"
        );
    }
}
