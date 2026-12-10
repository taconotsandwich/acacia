use std::mem::size_of;
use std::sync::Arc;

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_core::{AssetId, Color, Entity, ShaderBackend};
use acacia_ecs::{GlobalTransform3D, RenderLayers, World};
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, GpuDevice, PipelineCache, SamplerCache, TexturePool, TextureStore,
};
use acacia_material::{
    AlphaMode, LitPlugin, MaterialStore, OpaqueUnlitFeature, PbrPlugin, TransparentFeature, UnlitMaterial, UnlitPlugin,
};
use acacia_mesh::Mesh;
use acacia_mesh::primitives::cube_mesh;
use acacia_render::camera::{CameraClearMode, CurrentRenderCamera, CurrentRenderView};
use acacia_render::feature::RenderFeature;
use acacia_render::graph::RenderGraph;
use acacia_render::{FrameTarget, FrameTargetDescriptor, ScreenSize};
use acacia_render3d::{
    BillboardRenderer, Camera3D, DrawIndexedIndirectArgs, InstanceData, InstanceTable, MaterialId, MeshFilter3D,
    MeshRenderer3D, Projection,
};
use acacia_rhi::{BufferDescriptor, BufferUsages};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use glam::{Quat, Vec2, Vec3};

pub(super) const SIZE: u32 = 64;

pub(super) struct TestScene {
    pub app: App,
    pub target: FrameTarget,
    pub camera: Entity,
}

fn build_shaders(gpu: &GpuDevice) -> Arc<ShaderLibrary> {
    let backend = match gpu.backend().id {
        acacia_rhi::BackendId::METAL => ShaderBackend::Metal,
        acacia_rhi::BackendId::VULKAN => ShaderBackend::Ash,
        acacia_rhi::BackendId::WGPU => ShaderBackend::Wgpu,
        backend => panic!("unsupported renderer backend: {backend:?}"),
    };
    let library = acacia_shader_aot::build_shader_library(
        &[
            ("acacia-material", acacia_material::shader_registry::SHADER_VARIANT_SETS),
            ("acacia-light3d", acacia_light3d::shader_registry::VARIANT_SETS),
            ("acacia-render3d", acacia_render3d::shader_registry::VARIANT_SETS),
            ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
            ("acacia-post", acacia_post::shader_registry::VARIANT_SETS),
        ],
        &[backend],
    )
    .unwrap();
    Arc::new(library)
}

impl TestScene {
    pub(super) fn new(gpu: &GpuDevice) -> Self {
        let shaders = build_shaders(gpu);
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.add_resource(ShaderVariantCache::new(shaders));
        acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
        app.add_plugin(acacia_render3d::RenderPlugin3D);
        acacia_post::install_fullscreen_pipelines(&mut app.world);
        app.add_plugin(UnlitPlugin);
        app.add_plugin(LitPlugin);
        app.add_plugin(PbrPlugin);
        app.add_resource(ScreenSize {
            width: SIZE,
            height: SIZE,
        });
        app.world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        app.world.register_component::<RenderLayers>("RenderLayers");
        let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
            .with_debug_readback()
            .create(gpu, app.world.resource_mut::<TextureStore>());
        app.add_resource(target.clone());
        let camera = app.world.spawn();
        app.world.add_component(
            camera,
            Camera3D {
                projection: Projection::Orthographic {
                    left: -3.0,
                    right: 3.0,
                    bottom: -3.0,
                    top: 3.0,
                    near: 0.1,
                    far: 30.0,
                },
                clear_mode: CameraClearMode::SolidColor,
                clear_color: [0.0, 0.0, 0.0, 1.0],
                culling_mask: 1,
                ..Default::default()
            },
        );
        app.world.add_component(camera, GlobalTransform3D::identity());
        Self { app, target, camera }
    }

    pub(super) fn insert_blend_material(&mut self, color: Color) -> MaterialId {
        let material = MaterialId(AssetId::new());
        self.app.world.resource_mut::<MaterialStore>().insert(
            material,
            UnlitMaterial {
                base_color: color,
                alpha_mode: AlphaMode::Blend,
                ..Default::default()
            },
        );
        material
    }

    pub(super) fn spawn_mesh_with_material(
        &mut self,
        mesh: acacia_loader::Handle<Mesh>,
        material: MaterialId,
        pos: Vec3,
        scale: f32,
        sort: (u8, u16),
        layers: u32,
    ) -> Entity {
        let entity = self.app.world.spawn();
        self.app.world.add_component(
            entity,
            GlobalTransform3D {
                position: pos,
                rotation: Quat::IDENTITY,
                scale: Vec3::splat(scale),
            },
        );
        self.app.world.add_component(
            entity,
            MeshFilter3D {
                mesh,
                lod_meshes: Vec::new(),
            },
        );
        self.app.world.add_component(
            entity,
            MeshRenderer3D {
                material,
                sort_layer: sort.0,
                sort_order: sort.1,
                casts_shadows: false,
                ..Default::default()
            },
        );
        self.app.world.add_component(entity, RenderLayers(layers));
        entity
    }

    pub(super) fn spawn_billboard(
        &mut self,
        material: MaterialId,
        pos: Vec3,
        size: f32,
        sort: (u8, u16),
        layers: u32,
    ) -> Entity {
        let entity = self.app.world.spawn();
        self.app.world.add_component(
            entity,
            GlobalTransform3D {
                position: pos,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        self.app.world.add_component(
            entity,
            BillboardRenderer {
                material,
                size: Vec2::splat(size),
                sort_layer: sort.0,
                sort_order: sort.1,
            },
        );
        self.app.world.add_component(entity, RenderLayers(layers));
        entity
    }

    pub(super) fn spawn_cube(&mut self, pos: Vec3, color: Color, sort: (u8, u16), layers: u32) -> (Entity, MaterialId) {
        let material = self.insert_blend_material(color);
        let mesh = acacia_shader_test_support::loaded(cube_mesh());
        let entity = self.spawn_mesh_with_material(mesh, material, pos, 2.0, sort, layers);
        (entity, material)
    }

    pub(super) fn render_center_pixel(&mut self, gpu: &GpuDevice) -> [u8; 4] {
        self.app.run_frame(FrameExecution::UpdateAndRender);
        self.app
            .world
            .resource::<acacia_render::RenderGraph>()
            .compile()
            .unwrap();
        read_center_pixel(gpu, &self.app.world, self.target.texture)
    }
}

pub(super) fn read_center_pixel(gpu: &GpuDevice, world: &World, texture_id: acacia_gpu::GpuTextureId) -> [u8; 4] {
    let textures = world.resource::<TextureStore>();
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(texture_id).unwrap(),
        SIZE,
        SIZE,
    ));
    let idx = ((SIZE / 2 * SIZE + SIZE / 2) * 4) as usize;
    pixels[idx..idx + 4].try_into().unwrap()
}

pub(super) struct ReadbackBuffers {
    pub args: Vec<DrawIndexedIndirectArgs>,
    pub instances: Vec<InstanceData>,
}

pub(super) fn readback_transparent_graph(
    gpu: &GpuDevice,
    world: &mut World,
    max_args: usize,
    max_instances: usize,
) -> ReadbackBuffers {
    world.remove_resource::<CurrentRenderView>();
    world.remove_resource::<CurrentRenderCamera>();

    let args_bytes = (max_args.max(1) * size_of::<DrawIndexedIndirectArgs>()) as u64;
    let inst_bytes = (max_instances.max(1) * size_of::<InstanceData>()) as u64;
    let staging_args = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "test_trans_args_map",
            args_bytes,
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        ))
        .unwrap();
    let staging_inst = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "test_trans_inst_map",
            inst_bytes,
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        ))
        .unwrap();

    let staging_args_pass = staging_args.clone();
    let staging_inst_pass = staging_inst.clone();
    let mut graph = RenderGraph::new(16, 16);
    OpaqueUnlitFeature.build(&mut graph, world);
    TransparentFeature.build(&mut graph, world);
    graph.set_output("hdr");
    graph.add_compute_pass("test_transparent_readback", |b| {
        b.read_buffer("transparent_indirect_args");
        b.read_buffer("transparent_compacted_instances");
        b.keep();
        b.set_compute_execute_with_world(move |ctx, _world, res| {
            let args_buf = res
                .resource_names
                .get("transparent_indirect_args")
                .and_then(|id| res.allocations.buffer_handle(*id))
                .and_then(|h| res.buffers.get(h).ok())
                .expect("transparent_indirect_args present");
            let inst_buf = res
                .resource_names
                .get("transparent_compacted_instances")
                .and_then(|id| res.allocations.buffer_handle(*id))
                .and_then(|h| res.buffers.get(h).ok())
                .expect("transparent_compacted_instances present");
            ctx.copy_buffer(args_buf, 0, &staging_args_pass, 0, args_bytes.min(args_buf.size()));
            ctx.copy_buffer(inst_buf, 0, &staging_inst_pass, 0, inst_bytes.min(inst_buf.size()));
        });
    });

    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let pipelines = world.remove_resource::<PipelineCache>().unwrap();
    let groups = world.remove_resource::<BindGroupStore>().unwrap();
    let samplers = world.remove_resource::<SamplerCache>().unwrap();
    let mut tex_pool = TexturePool::new();
    let mut buf_pool = BufferPool::new();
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
        .expect("transparent readback graph executes");
    world.insert_resource(textures);
    world.insert_resource(buffers);
    world.insert_resource(pipelines);
    world.insert_resource(groups);
    world.insert_resource(samplers);

    let raw_args = pollster::block_on(gpu.read_buffer(&staging_args, 0..args_bytes, None)).unwrap();
    let raw_inst = pollster::block_on(gpu.read_buffer(&staging_inst, 0..inst_bytes, None)).unwrap();

    ReadbackBuffers {
        args: bytemuck::cast_slice(&raw_args).to_vec(),
        instances: bytemuck::cast_slice(&raw_inst).to_vec(),
    }
}

#[derive(Clone, Copy)]
pub(super) struct FixtureItem {
    pub entity: Entity,
    pub pos: Vec3,
    pub sort_layer: u8,
    pub sort_order: u16,
    pub layer_mask: u32,
    pub expected_index_count: u32,
}

pub(super) fn cpu_reference_order(
    items: &[FixtureItem],
    table: &InstanceTable,
    camera: &Camera3D,
    transform: &GlobalTransform3D,
) -> Vec<(u32, u32)> {
    let frustum = camera.frustum(transform);
    let mut visible: Vec<(FixtureItem, f32)> = items
        .iter()
        .copied()
        .filter_map(|item| {
            if (item.layer_mask & camera.culling_mask) == 0 {
                return None;
            }
            let slot = table.slot_of(item.entity).expect("table slot");
            let rec = table.record(slot);
            if rec.bounds_radius > 0.0
                && rec.bounds_radius.is_finite()
                && !frustum.contains_sphere(Vec3::from_array(rec.bounds_center), rec.bounds_radius)
            {
                return None;
            }
            let delta = item.pos - transform.position;
            let dist_sq = delta.x * delta.x + delta.y * delta.y + delta.z * delta.z;
            Some((item, dist_sq))
        })
        .collect();

    visible.sort_by(|(a, dist_a), (b, dist_b)| {
        (a.sort_layer, a.sort_order)
            .cmp(&(b.sort_layer, b.sort_order))
            .then_with(|| dist_b.total_cmp(dist_a))
            .then_with(|| a.entity.index().cmp(&b.entity.index()))
    });
    visible
        .into_iter()
        .map(|(item, _)| (item.entity.index(), item.expected_index_count))
        .collect()
}

pub(super) fn decode_interleaved_or_multimesh_order(
    rb: &ReadbackBuffers,
    candidate_count: usize,
    group_count: usize,
    first_instance_supported: bool,
    min_storage_align: u32,
) -> Vec<((u32, u32), (u32, i32))> {
    let stride = if first_instance_supported {
        1
    } else {
        acacia_material::opaque_batches::builder::instance_slice_alignment(min_storage_align) as usize
    };
    let mut drawn = Vec::new();
    for r in 0..candidate_count {
        let mut live_in_rank = 0usize;
        for g in 0..group_count {
            let arg = rb.args[r * group_count + g];
            if arg.instance_count == 0 {
                continue;
            }
            assert_eq!(arg.instance_count, 1, "rank-major indirect draw emits 1 instance");
            live_in_rank += 1;
            let slot = if first_instance_supported {
                arg.first_instance as usize
            } else {
                assert_eq!(arg.first_instance, 0);
                r * stride
            };
            drawn.push((
                (rb.instances[slot].entity_index, arg.index_count),
                (arg.first_index, arg.base_vertex),
            ));
        }
        assert!(live_in_rank <= 1, "at most one group may be active per rank");
    }
    drawn
}

pub(super) fn wide_ortho_camera() -> Camera3D {
    Camera3D {
        projection: Projection::Orthographic {
            left: -100.0,
            right: 100.0,
            bottom: -100.0,
            top: 100.0,
            near: 0.1,
            far: 200.0,
        },
        culling_mask: u32::MAX,
        clear_mode: CameraClearMode::SolidColor,
        clear_color: [0.0, 0.0, 0.0, 1.0],
        ..Default::default()
    }
}
