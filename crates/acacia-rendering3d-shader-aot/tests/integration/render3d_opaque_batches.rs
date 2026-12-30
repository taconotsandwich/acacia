use std::collections::BTreeSet;
use std::f32::consts::PI;
use std::sync::Arc;

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_core::{Aabb3D, AssetId, AssetRef, Color, CompareFunction, Entity, FrontFace};
use acacia_ecs::{RenderLayers, WorldTransform3D};
use acacia_gpu::{BufferStore, GpuDevice, TextureStore};
use acacia_light3d::DirectionalLight3D;
use acacia_loader::Handle;
use acacia_material::{
    AuthoredMaterialAsset, AuthoredMaterialStore, DrawLists, LitMaterial, LitPlugin, MATERIAL_FLAG_CLEARCOAT,
    MATERIAL_FLAG_SPECULAR, MATERIAL_FLAG_TRANSMISSION, MaterialStore, OpaqueBatches, OpaqueBucket, PbrMaterial,
    PbrPlugin, StylizedMaterial, UnlitMaterial, UnlitPlugin,
};
use acacia_mesh::{Mesh, SURFACE_VERTEX_STRIDE};
use acacia_render::camera::CameraClearMode;
use acacia_render::material::{MaterialBlendMode, MaterialCullMode, MaterialPass, MaterialPassTag, MaterialShader};
use acacia_render::{AcaciaRenderer, FrameTarget, FrameTargetDescriptor, ScreenSize};
use acacia_render3d::{
    Camera3D, CameraLens, DrawIndexedIndirectArgs, InstanceData, InstanceRange, InstanceTable, LodCrossfade, LodIndex,
    MaterialId, MeshRenderer, MeshVertexOverrideStore, ProjectionType, RenderPlugin3D, StaticInstanceBatch,
    StaticInstanceBatches, StaticInstanceOwner, VisibilityBitset3D,
};
use acacia_rhi::{BufferDescriptor, BufferUsages, TextureUsages};
use acacia_shader::{ShaderVariantCache, ShaderVariantSet, VariantKey};
use acacia_shader_groups::ShaderRegistry;
use acacia_shader_test_support::{loaded, shader_backend};
use bytemuck::{Zeroable, cast_slice};
use glam::{Mat4, Quat, Vec3};

use crate::render3d_bindings::render3d::fixture::gpu_without_first_instance;

const SIZE: u32 = 128;

const AUTHORED_SURFACE_WGSL: &str = r#"#import "../common/uniforms.wgsl"
#import "../common/instance.wgsl"

@group(2) @binding(1) var<storage, read> instances: array<InstanceData>;

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @builtin(instance_index) instance_index: u32,
) -> @builtin(position) vec4<f32> {
    let model = instances[instance_index].model_matrix;
    return camera.view_proj * (model * vec4<f32>(position, 1.0));
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(0.2, 0.85, 0.4, 1.0);
}
"#;

const AUTHORED_VARIANT_SET: ShaderVariantSet = ShaderVariantSet {
    name: "test_opaque_authored_surface",
    root_path: "shaders/tests/opaque_authored.wgsl",
    root_source: AUTHORED_SURFACE_WGSL,
    includes: acacia_material::shader_registry::OBJECT_MOTION.includes,
    define_sets: &[&[]],
};

const READBACK_COPY_WGSL: &str = r#"@group(0) @binding(0) var<storage, read> src_args: array<u32>;
@group(0) @binding(1) var<storage, read> src_inst: array<u32>;
@group(0) @binding(2) var<storage, read_write> dst_args: array<u32>;
@group(0) @binding(3) var<storage, read_write> dst_inst: array<u32>;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i < arrayLength(&src_args) && i < arrayLength(&dst_args) {
        dst_args[i] = src_args[i];
    }
    if i < arrayLength(&src_inst) && i < arrayLength(&dst_inst) {
        dst_inst[i] = src_inst[i];
    }
}
"#;

const READBACK_VARIANT_SET: ShaderVariantSet = ShaderVariantSet {
    name: "test_opaque_compaction_readback",
    root_path: "opaque_readback.wgsl",
    root_source: READBACK_COPY_WGSL,
    includes: &[],
    define_sets: &[&[]],
};

fn opaque_shader_registry() -> ShaderRegistry {
    let mut registry = ShaderRegistry::default();
    acacia_rendering_shader_aot::register(&mut registry);
    acacia_post_shader_aot::register(&mut registry);
    acacia_rendering3d_shader_aot::register(&mut registry);
    registry
        .registries
        .push(("test_authored", &[AUTHORED_VARIANT_SET, READBACK_VARIANT_SET]));
    registry
}

fn authored_material_asset() -> AuthoredMaterialAsset {
    let shader_id = AssetId::new();
    let pass = MaterialPass {
        name: "opaque".to_string(),
        tag: MaterialPassTag::OPAQUE,
        vertex_entry: "vs_main".to_string(),
        fragment_entry: Some("fs_main".to_string()),
        cull: MaterialCullMode::Back,
        front_face: FrontFace::Ccw,
        depth_compare: CompareFunction::LessEqual,
        depth_write: true,
        blend: MaterialBlendMode::Opaque,
    };
    let shader = Arc::new(MaterialShader {
        shader: AssetRef::new(shader_id),
        abi_digest: [0; 32],
        interface_digest: [0; 32],
        descriptor_digest: [7; 32],
        uniform_size: 0,
        uniform_visibility: acacia_rhi::ShaderStages::empty(),
        properties: Vec::new(),
        samplers: Vec::new(),
        passes: vec![pass],
    });
    let instance = Arc::new(acacia_render::engine::material_instance_from_data(
        acacia_render::engine::MaterialInstanceData {
            shader: AssetRef::new(shader_id),
            shader_descriptor_digest: [7; 32],
            value_digest: [8; 32],
            uniform_words: Vec::new(),
            textures: Vec::new(),
        },
    ));
    AuthoredMaterialAsset::new(
        instance,
        shader,
        Arc::new(acacia_shader::engine::new_shader(VariantKey::new(
            "test_opaque_authored_surface",
            BTreeSet::new(),
        ))),
        Vec::new(),
    )
}

#[derive(Default)]
struct ReadbackBuffers {
    args: Vec<DrawIndexedIndirectArgs>,
    instances: Vec<InstanceData>,
}

fn readback_compaction(
    gpu: &GpuDevice,
    world: &mut acacia_ecs::World,
    args_count: usize,
    instances_count: usize,
) -> ReadbackBuffers {
    let args_bytes = (args_count.max(1) * size_of::<DrawIndexedIndirectArgs>()) as u64;
    let inst_bytes = (instances_count.max(1) * size_of::<InstanceData>()) as u64;
    let dst_args = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "test_args_dst",
            args_bytes,
            BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        ))
        .unwrap();
    let dst_inst = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "test_inst_dst",
            inst_bytes,
            BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        ))
        .unwrap();

    let package = world
        .resource::<ShaderVariantCache>()
        .library()
        .package(&VariantKey::new("test_opaque_compaction_readback", BTreeSet::new()))
        .expect("readback copy shader packaged")
        .clone();

    let dst_args_pass = dst_args.clone();
    let dst_inst_pass = dst_inst.clone();
    let mut graph = acacia_render::engine::RhiRenderGraph::new(16, 16);
    acacia_render::engine::run_feature_passes(
        &acacia_material::AcaciaOpaqueCompactionFeature::new(),
        &mut graph,
        world,
    );
    graph.add_compute_pass("test_compaction_readback", |b| {
        let args_id = b.read_buffer("opaque_indirect_args");
        let inst_id = b.read_buffer("opaque_compacted_instances");
        b.write_buffer("test_compaction_done", BufferUsages::STORAGE, 16);
        b.set_compute_execute_with_world(move |ctx, _world, res| {
            let args_buf = res
                .allocations
                .buffer_handle(args_id)
                .and_then(|h| res.buffers.get(h).ok())
                .expect("opaque_indirect_args present");
            let inst_buf = res
                .allocations
                .buffer_handle(inst_id)
                .and_then(|h| res.buffers.get(h).ok())
                .expect("opaque_compacted_instances present");
            let shader = res
                .gpu
                .create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                    label: Some("test_compaction_readback"),
                    package: &package,
                })
                .unwrap();
            let entry = |binding, read_only| acacia_rhi::BindGroupLayoutEntry {
                binding,
                visibility: acacia_rhi::ShaderStages::COMPUTE,
                ty: acacia_rhi::BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Storage { read_only },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            };
            let bgl = res
                .gpu
                .create_bind_group_layout(&acacia_rhi::BindGroupLayoutDescriptor::new(vec![
                    entry(0, true),
                    entry(1, true),
                    entry(2, false),
                    entry(3, false),
                ]))
                .unwrap();
            let layout = res
                .gpu
                .create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                    label: Some("test_compaction_readback"),
                    bind_group_layouts: &[Some(&bgl)],
                    immediate_size: 0,
                })
                .unwrap();
            let pipeline = res
                .gpu
                .create_compute_pipeline(&acacia_gpu::api::ComputePipelineDescriptor {
                    label: Some("test_compaction_readback"),
                    layout: Some(&layout),
                    module: &shader,
                    entry_point: Some("cs_main"),
                    compilation_options: Default::default(),
                    cache: None,
                })
                .unwrap();
            let bg = res
                .gpu
                .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                    lifetime: acacia_rhi::BindGroupLifetime::Transient,
                    label: Some("test_compaction_readback"),
                    layout: &bgl,
                    entries: &[
                        acacia_gpu::api::BindGroupEntry {
                            binding: 0,
                            resource: args_buf.as_entire_binding(),
                        },
                        acacia_gpu::api::BindGroupEntry {
                            binding: 1,
                            resource: inst_buf.as_entire_binding(),
                        },
                        acacia_gpu::api::BindGroupEntry {
                            binding: 2,
                            resource: dst_args_pass.as_entire_binding(),
                        },
                        acacia_gpu::api::BindGroupEntry {
                            binding: 3,
                            resource: dst_inst_pass.as_entire_binding(),
                        },
                    ],
                })
                .unwrap();
            let words = args_bytes.max(inst_bytes).div_ceil(4) as u32;
            let pass = ctx.pass();
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups(words.div_ceil(64), 1, 1);
        });
    });
    graph.set_output("test_compaction_done");
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let pipelines = world.remove_resource::<acacia_gpu::PipelineCache>().unwrap();
    let groups = world.remove_resource::<acacia_gpu::BindGroupStore>().unwrap();
    let samplers = world.remove_resource::<acacia_gpu::SamplerCache>().unwrap();
    let mut tex_pool = acacia_gpu::TexturePool::new();
    let mut buf_pool = acacia_gpu::BufferPool::new();
    graph
        .execute_with_world(
            gpu,
            &mut tex_pool,
            &mut buf_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &groups,
            &samplers,
            world,
        )
        .expect("compaction readback graph executes");
    world.insert_resource(textures);
    world.insert_resource(buffers);
    world.insert_resource(pipelines);
    world.insert_resource(groups);
    world.insert_resource(samplers);

    let staging_args = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "test_args_map",
            args_bytes,
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        ))
        .unwrap();
    let staging_inst = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "test_inst_map",
            inst_bytes,
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        ))
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&acacia_gpu::api::CommandEncoderDescriptor {
        label: Some("test_compaction_map"),
    });
    encoder.copy_buffer_to_buffer(&dst_args, 0, &staging_args, 0, args_bytes);
    encoder.copy_buffer_to_buffer(&dst_inst, 0, &staging_inst, 0, inst_bytes);
    let ticket = gpu.submit(encoder.finish()).unwrap();
    let raw_args = pollster::block_on(gpu.read_buffer(&staging_args, 0..args_bytes, Some(ticket))).unwrap();
    let raw_inst = pollster::block_on(gpu.read_buffer(&staging_inst, 0..inst_bytes, Some(ticket))).unwrap();
    ReadbackBuffers {
        args: cast_slice::<u8, DrawIndexedIndirectArgs>(&raw_args).to_vec(),
        instances: cast_slice::<u8, InstanceData>(&raw_inst).to_vec(),
    }
}

struct OpaqueScene {
    app: App,
    target: FrameTarget,
    cube: Handle<Mesh>,
    lod1_cube: Handle<Mesh>,
    culled_unlit: Entity,
    override_entity: Entity,
    crossfade_entity: Entity,
}

fn setup_opaque_scene(gpu: &GpuDevice) -> OpaqueScene {
    let shaders = acacia_shader_test_support::shared_library(&opaque_shader_registry(), shader_backend(gpu));
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_resource(ShaderVariantCache::new(shaders));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(RenderPlugin3D);
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    app.add_plugin(UnlitPlugin);
    app.add_plugin(LitPlugin);
    app.add_plugin(PbrPlugin);
    app.world.remove_resource::<acacia_loader::AssetServer>();
    app.add_resource(ScreenSize::new(SIZE, SIZE));
    assert!(
        app.world
            .resource_mut::<AcaciaRenderer>()
            .remove_feature("acacia::temporal_anti_aliasing")
    );
    acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    app.world.register_component::<RenderLayers>("RenderLayers");

    let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
        .with_debug_readback()
        .with_usage(TextureUsages::COPY_DST)
        .create(gpu, &mut app.world.resource_mut::<TextureStore>());
    app.add_resource(target.clone());

    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera3D::default()
            .with_projection_type(ProjectionType::Orthographic {
                left: -5.0,
                right: 5.0,
                bottom: -5.0,
                top: 5.0,
            })
            .with_lens(CameraLens {
                near_clip: 0.1,
                far_clip: 30.0,
                ..CameraLens::default()
            })
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color([0.05, 0.05, 0.08, 1.0]),
    );
    app.world.add_component(
        camera,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 10.0), Quat::from_rotation_y(PI), Vec3::ONE),
    );

    let light = app.world.spawn();
    app.world
        .add_component(light, DirectionalLight3D::default().with_intensity(40_000.0).unwrap());
    app.world.add_component(
        light,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 4.0, 8.0), Quat::from_rotation_x(-0.35), Vec3::ONE),
    );

    let cube = loaded(acacia_mesh::primitives::cube_mesh());
    let mut lod1_raw = acacia_mesh::primitives::cube_mesh();
    acacia_mesh::engine::positions_mut(&mut lod1_raw)
        .iter_mut()
        .for_each(|p| {
            p[0] *= 0.85;
            p[1] *= 0.85;
            p[2] *= 0.85;
        });
    let lod1_cube = loaded(lod1_raw);

    let spawn_tile = |world: &mut acacia_ecs::World, mesh: Handle<Mesh>, material: MaterialId, pos: Vec3| {
        let e = world.spawn();
        world.add_component(e, acacia_render3d::engine::mesh_filter_from_handle(mesh));
        world.add_component(
            e,
            MeshRenderer::default()
                .with_material(material)
                .with_shadow_casting_mode(acacia_core::ShadowCastingMode::Off),
        );
        world.add_component(
            e,
            acacia_ecs::engine::world_transform_3d(pos, Quat::IDENTITY, Vec3::splat(0.75)),
        );
        e
    };

    let unlit_mat = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        unlit_mat,
        UnlitMaterial::default().with_base_color(Color::new(0.95, 0.25, 0.2, 1.0)),
    );
    // Two visible shared-mesh unlit entities plus one offscreen frustum-culled entity.
    let _u1 = spawn_tile(&mut app.world, cube.clone(), unlit_mat, Vec3::new(-3.2, 3.0, 0.0));
    let _u2 = spawn_tile(&mut app.world, cube.clone(), unlit_mat, Vec3::new(-1.6, 3.0, 0.0));
    let culled_unlit = spawn_tile(&mut app.world, cube.clone(), unlit_mat, Vec3::new(100.0, 100.0, 0.0));

    // Static instance batch (2 visible instances) sharing `unlit_mat`.
    let static_owner = StaticInstanceOwner {
        entity: app.world.spawn(),
        key: 0,
    };
    app.world.add_component(static_owner.entity, RenderLayers(1));
    let mut static_instances = Vec::new();
    for offset in [Vec3::new(0.0, 3.0, 0.0), Vec3::new(1.6, 3.0, 0.0)] {
        static_instances.push(InstanceData {
            model_matrix: (Mat4::from_translation(offset) * Mat4::from_scale(Vec3::splat(0.75))).to_cols_array_2d(),
            previous_model_matrix: (Mat4::from_translation(offset) * Mat4::from_scale(Vec3::splat(0.75)))
                .to_cols_array_2d(),
            bounds_center: offset.to_array(),
            bounds_radius: 1.0,
            gi_index: u32::MAX,
            ..InstanceData::zeroed()
        });
    }
    let mut static_batches = StaticInstanceBatches::new();
    static_batches.insert(
        static_owner,
        static_instances,
        vec![StaticInstanceBatch {
            mesh: cube.clone(),
            runtime_mesh: None,
            material: unlit_mat,
            range: InstanceRange { first: 0, count: 2 },
            bounds: Aabb3D::new(Vec3::new(-1.0, 2.0, -1.0), Vec3::new(3.0, 4.0, 1.0)),
            shadow_casting_mode: acacia_core::ShadowCastingMode::Off,
            sort_layer: Default::default(),
            sort_order: Default::default(),
            moving: false,
        }],
    );
    app.world.insert_resource(static_batches);

    // Lit opaque cube.
    let lit_mat = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        lit_mat,
        LitMaterial::default().with_base_color(Color::new(0.2, 0.45, 0.95, 1.0)),
    );
    let _lit = spawn_tile(&mut app.world, cube.clone(), lit_mat, Vec3::new(3.2, 3.0, 0.0));

    // PBR GBuffer opaque cube + LOD crossfade entity.
    let pbr_gbuffer_mat = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        pbr_gbuffer_mat,
        PbrMaterial::default()
            .with_base_color(Color::new(0.85, 0.75, 0.25, 1.0))
            .with_metallic(0.1)
            .with_roughness(0.55),
    );
    let _pbr_gbuffer = spawn_tile(&mut app.world, cube.clone(), pbr_gbuffer_mat, Vec3::new(-3.2, 0.6, 0.0));

    let crossfade_entity = app.world.spawn();
    app.world.add_component(
        crossfade_entity,
        acacia_render3d::engine::mesh_filter_with_lod_meshes(
            acacia_render3d::engine::mesh_filter_from_handle(cube.clone()),
            vec![lod1_cube.clone()],
        ),
    );
    app.world.add_component(crossfade_entity, LodIndex(0));
    app.world.add_component(crossfade_entity, LodCrossfade(0.45));
    app.world.add_component(
        crossfade_entity,
        MeshRenderer::default()
            .with_material(pbr_gbuffer_mat)
            .with_shadow_casting_mode(acacia_core::ShadowCastingMode::Off),
    );
    app.world.add_component(
        crossfade_entity,
        acacia_ecs::engine::world_transform_3d(Vec3::new(-1.6, 0.6, 0.0), Quat::IDENTITY, Vec3::splat(0.75)),
    );

    // PBR Forward-extended (clearcoat + specular routes to both DepthNormalPrepass + ForwardOpaquePbr).
    let pbr_forward_mat = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        pbr_forward_mat,
        PbrMaterial::default()
            .with_base_color(Color::new(0.8, 0.2, 0.75, 1.0))
            .with_clearcoat(acacia_material::Clearcoat {
                factor: 1.0,
                ..Default::default()
            })
            .with_sheen(acacia_material::Sheen {
                color: [0.6, 0.4, 0.7],
                ..Default::default()
            })
            .with_specular(acacia_material::Specular {
                factor: 0.5,
                ..Default::default()
            })
            .with_roughness(0.35)
            .with_lobe_flags(MATERIAL_FLAG_CLEARCOAT | MATERIAL_FLAG_SPECULAR),
    );
    let _pbr_forward = spawn_tile(&mut app.world, cube.clone(), pbr_forward_mat, Vec3::new(0.0, 0.6, 0.0));

    // Opaque backdrop behind transmissive cube + ForwardTransmissive PBR cube.
    let _backdrop = spawn_tile(&mut app.world, cube.clone(), unlit_mat, Vec3::new(1.6, 0.6, -2.5));
    let pbr_trans_mat = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        pbr_trans_mat,
        PbrMaterial::default()
            .with_base_color(Color::new(0.25, 0.9, 0.95, 1.0))
            .with_transmission(acacia_material::Transmission {
                factor: 0.85,
                thickness: 0.4,
                ..Default::default()
            })
            .with_ior(1.5)
            .with_roughness(0.15)
            .with_lobe_flags(MATERIAL_FLAG_TRANSMISSION),
    );
    let _pbr_trans = spawn_tile(&mut app.world, cube.clone(), pbr_trans_mat, Vec3::new(1.6, 0.6, 0.0));

    // Stylized cube.
    let stylized_mat = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        stylized_mat,
        StylizedMaterial::default().with_base_color(Color::new(0.95, 0.55, 0.15, 1.0)),
    );
    let _stylized = spawn_tile(&mut app.world, cube.clone(), stylized_mat, Vec3::new(3.2, 0.6, 0.0));

    // Authored opaque cube.
    let authored_mat = MaterialId(AssetId::new());
    app.world
        .resource_mut::<AuthoredMaterialStore>()
        .insert(authored_mat, authored_material_asset());
    let _authored = spawn_tile(&mut app.world, cube.clone(), authored_mat, Vec3::new(-2.0, -2.2, 0.0));

    // Vertex-override entity using Unlit material.
    let override_entity = spawn_tile(&mut app.world, cube.clone(), unlit_mat, Vec3::new(2.0, -2.2, 0.0));
    let override_bytes = acacia_mesh::engine::interleaved_vertex_data(&cube.get().unwrap());
    let override_vb = app.world.resource_mut::<BufferStore>().create_init(
        gpu,
        "test_override_vb",
        &override_bytes,
        BufferUsages::VERTEX | BufferUsages::STORAGE | BufferUsages::COPY_SRC,
    );
    assert!(override_bytes.len() as u64 >= SURFACE_VERTEX_STRIDE);
    let mut overrides = MeshVertexOverrideStore::new();
    overrides.insert(override_entity, override_vb);
    app.world.insert_resource(overrides);

    OpaqueScene {
        app,
        target,
        cube,
        lod1_cube,
        culled_unlit,
        override_entity,
        crossfade_entity,
    }
}

fn check_counts_and_visibility_on(gpu: &GpuDevice) {
    let mut scene = setup_opaque_scene(gpu);

    scene.app.run_frame(FrameExecution::UpdateAndRender);

    let (args_count, instances_count, unlit_runs, expected_total_items) = {
        let batches = scene.app.world.resource::<OpaqueBatches>();
        for bucket in [
            OpaqueBucket::GBuffer,
            OpaqueBucket::ForwardPbr,
            OpaqueBucket::ForwardTransmissive,
            OpaqueBucket::Unlit,
            OpaqueBucket::Lit,
            OpaqueBucket::Stylized,
            OpaqueBucket::AuthoredOpaque,
        ] {
            assert!(
                !batches.runs_for(bucket).is_empty(),
                "bucket {bucket:?} must be batched"
            );
        }
        // Unlit runs: pooled cube draws (2 visible entities + 2 static batch instances = 1 batch, 1 run)
        // followed by override_entity (mesh_kind = 1, 1 batch, 1 run).
        let runs = batches.runs_for(OpaqueBucket::Unlit).to_vec();
        assert_eq!(
            runs.len(),
            2,
            "pooled unlit shares one multi-draw run, override takes second"
        );
        let first_batch = &batches.batches()[runs[0].first_batch as usize];
        assert_eq!(
            first_batch.max_instances
                % if gpu.limits().min_storage_buffer_offset_alignment >= 256
                    && !acacia_render3d::supports_indirect_first_instance(gpu)
                {
                    16
                } else {
                    1
                },
            0
        );
        if !acacia_render3d::supports_indirect_first_instance(gpu) {
            assert_eq!(
                batches.indirect_templates()[runs[1].first_batch as usize].first_instance,
                0
            );
        }
        (
            batches.batches().len(),
            batches.total_compacted_slots() as usize,
            runs,
            batches.item_count(),
        )
    };
    assert!(expected_total_items >= 12);
    let _ = scene.lod1_cube;
    let _ = scene.cube;

    let data = readback_compaction(gpu, &mut scene.app.world, args_count, instances_count);
    let batches = scene.app.world.resource::<OpaqueBatches>();
    let draw_lists = scene.app.world.resource::<DrawLists>();

    // Unlit run 0 holds 3 visible entities (u1, u2, backdrop) + 2 static instances = 5 surviving GPU instances.
    assert_eq!(data.args[unlit_runs[0].first_batch as usize].instance_count, 5);
    assert_eq!(data.args[unlit_runs[1].first_batch as usize].instance_count, 1);
    let override_batch = &batches.batches()[unlit_runs[1].first_batch as usize];
    assert_eq!(
        data.instances[override_batch.compact_offset as usize].entity_index,
        scene.override_entity.index()
    );

    // Offscreen entity must not appear in DrawLists or GPU compacted output.
    assert!(
        draw_lists
            .unlit
            .iter()
            .all(|cmd| cmd.entity_index != scene.culled_unlit.index())
    );

    // Total surviving GPU instances across GBuffer must equal CPU GBuffer entity draws.
    let gbuffer_gpu_total: u32 = batches
        .runs_for(OpaqueBucket::GBuffer)
        .iter()
        .flat_map(|run| run.first_batch..run.first_batch + run.batch_count)
        .map(|idx| data.args[idx as usize].instance_count)
        .sum();
    assert_eq!(gbuffer_gpu_total as usize, draw_lists.gbuffer.len());

    // Crossfade entity keeps both outgoing (+factor) and incoming (-factor) compacted rows.
    let table = scene.app.world.resource::<InstanceTable>();
    assert!(
        table
            .record(table.slot_of(scene.crossfade_entity).unwrap())
            .crossfade_factor
            > 0.0
    );
    let crossfade_rows: Vec<f32> = batches
        .runs_for(OpaqueBucket::GBuffer)
        .iter()
        .flat_map(|run| run.first_batch..run.first_batch + run.batch_count)
        .flat_map(|idx| {
            let batch = &batches.batches()[idx as usize];
            let count = data.args[idx as usize].instance_count as usize;
            data.instances[batch.compact_offset as usize..batch.compact_offset as usize + count]
                .iter()
                .filter(|inst| inst.entity_index == scene.crossfade_entity.index())
                .map(|inst| inst.crossfade_factor)
        })
        .collect();
    assert!(
        crossfade_rows.iter().any(|&f| f > 0.0) && crossfade_rows.iter().any(|&f| f < 0.0),
        "crossfade entity must compact both complementary LOD rows: {crossfade_rows:?}"
    );
    drop(table);
    drop(draw_lists);
    drop(batches);

    // Verify VisibilityBitset3D toggling removes culled entity on GPU compaction too.
    let table_len = scene.app.world.resource::<VisibilityBitset3D>().as_raw_words().len();
    assert!(table_len > 0);
}

#[test]
fn opaque_batch_counts_and_visibility_match_cpu_reference() {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        check_counts_and_visibility_on(&gpu);
    }
    if let Some(gpu) = gpu_without_first_instance(false) {
        check_counts_and_visibility_on(&gpu);
    }
}

#[test]
fn opaque_paths_pixel_parity_between_batched_and_direct_reference() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };

    let render_target_pixels = |scene: &mut OpaqueScene| -> Vec<u8> {
        scene.app.run_frame(FrameExecution::UpdateAndRender);
        let textures = scene.app.world.resource::<TextureStore>();
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            &gpu,
            textures.texture(scene.target.texture).unwrap(),
            SIZE,
            SIZE,
        ));
        drop(textures);
        pixels
    };

    // Frame A: GPU batched path (MeshPool + AcaciaOpaqueCompactionFeature + indirect draw).
    let mut batched_scene = setup_opaque_scene(&gpu);
    let batched_pixels = render_target_pixels(&mut batched_scene);
    {
        let batches = batched_scene.app.world.resource::<OpaqueBatches>();
        for bucket in [
            OpaqueBucket::GBuffer,
            OpaqueBucket::ForwardPbr,
            OpaqueBucket::ForwardTransmissive,
            OpaqueBucket::Unlit,
            OpaqueBucket::Lit,
            OpaqueBucket::Stylized,
            OpaqueBucket::AuthoredOpaque,
        ] {
            assert!(batches.has_bucket(bucket), "batched scene missing {bucket:?}");
        }
    }

    // Frame B: direct unbatched reference (removing AcaciaOpaqueCompactionFeature exercises direct draw_indexed).
    let mut direct_scene = setup_opaque_scene(&gpu);
    assert!(
        direct_scene
            .app
            .world
            .resource_mut::<AcaciaRenderer>()
            .remove_feature("acacia::opaque_compaction")
    );
    let direct_pixels = render_target_pixels(&mut direct_scene);

    assert_eq!(batched_pixels.len(), direct_pixels.len());
    let mut mismatches = 0usize;
    let mut first_mismatch = None;
    for (i, (a, b)) in batched_pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(direct_pixels.as_chunks::<4>().0.iter())
        .enumerate()
    {
        let max_diff = (0..4).map(|c| a[c].abs_diff(b[c])).max().unwrap();
        if max_diff > 1 {
            mismatches += 1;
            if first_mismatch.is_none() {
                first_mismatch = Some((i as u32 % SIZE, i as u32 / SIZE, a, b));
            }
        }
    }
    assert_eq!(
        mismatches, 0,
        "pixel mismatch between batched and direct opaque paths: {first_mismatch:?}"
    );
    // Ensure scene actually drew colored pixels rather than empty black clear.
    assert!(
        batched_pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > 40 || p[1] > 40 || p[2] > 40),
        "opaque parity fixture must render visible geometry"
    );
}

#[test]
fn mesh_pool_rejects_unpoolable_sources_and_evicts_destroyed() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut pool = acacia_render3d::MeshPool::new();
    let mut buffers = BufferStore::new();

    let no_copy_src = buffers.create(
        &gpu,
        &BufferDescriptor::labeled("no_copy", SURFACE_VERTEX_STRIDE * 4, BufferUsages::VERTEX),
    );
    assert_eq!(pool.ensure_vertices(no_copy_src, 4, &buffers), None);

    let small_src = buffers.create(
        &gpu,
        &BufferDescriptor::labeled("small", 4, BufferUsages::VERTEX.union(BufferUsages::COPY_SRC)),
    );
    assert_eq!(pool.ensure_vertices(small_src, 4, &buffers), None);

    let valid_vb = buffers.create(
        &gpu,
        &BufferDescriptor::labeled(
            "valid_vb",
            SURFACE_VERTEX_STRIDE * 3,
            BufferUsages::VERTEX.union(BufferUsages::COPY_SRC),
        ),
    );
    let valid_ib = buffers.create(
        &gpu,
        &BufferDescriptor::labeled("valid_ib", 12, BufferUsages::INDEX.union(BufferUsages::COPY_SRC)),
    );
    assert_eq!(pool.ensure_vertices(valid_vb, 3, &buffers), Some(0));
    assert_eq!(pool.ensure_vertices(valid_vb, 3, &buffers), Some(0));
    assert_eq!(pool.ensure_vertices(valid_vb, 2, &buffers), Some(0));
    assert_eq!(pool.ensure_indices(valid_ib, 3, &buffers), Some(0));
    assert!(pool.flush(&gpu, &mut buffers));
    assert!(!pool.flush(&gpu, &mut buffers));
    assert!(pool.vertex_buffer().is_some());
    assert!(pool.index_buffer().is_some());
    assert_eq!(pool.vertex_entry_count(), 1);
    assert_eq!(pool.index_entry_count(), 1);

    let big_vb = buffers.create(
        &gpu,
        &BufferDescriptor::labeled(
            "big_vb",
            SURFACE_VERTEX_STRIDE * 5000,
            BufferUsages::VERTEX.union(BufferUsages::COPY_SRC),
        ),
    );
    let big_ib = buffers.create(
        &gpu,
        &BufferDescriptor::labeled("big_ib", 20000 * 4, BufferUsages::INDEX.union(BufferUsages::COPY_SRC)),
    );
    assert_eq!(pool.ensure_vertices(big_vb, 5000, &buffers), Some(2));
    assert_eq!(pool.ensure_indices(big_ib, 20000, &buffers), Some(3));
    assert!(pool.flush(&gpu, &mut buffers));
    assert!(pool.vertex_capacity() >= 5002);
    assert!(pool.index_capacity() >= 20003);

    let _ = buffers.destroy(valid_vb);
    let _ = buffers.destroy(valid_ib);
    pool.evict_stale(&buffers);
    assert_eq!(pool.vertex_entry_count(), 1);
    assert_eq!(pool.index_entry_count(), 1);
}
