use std::sync::{Arc, Mutex, PoisonError};

use acacia_core::{Asset, AssetId, Rect, ShaderBackend};
use acacia_ecs::RenderLayers;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::world::World;
use acacia_gpu::api::{CommandEncoderDescriptor, RenderPassColorAttachment, RenderPassDescriptor};
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, GpuDevice, GpuTextureId, PipelineCache, SamplerCache, TexturePool,
    TextureStore,
};
use acacia_loader::Handle;
use acacia_render::camera::{
    CameraClearMode, CurrentRenderCameraOutput, CurrentRenderView, EnvironmentEffects, RenderViewSpace,
};
use acacia_render::frame_target::FrameTargetKind;
use acacia_render::motion::{MOTION, MOTION_FORMAT};
use acacia_render::{ViewHistoryStore, ViewKey, ViewShape, ViewTarget, engine::RhiRenderGraph};
use acacia_rhi::{
    AttachmentOps, Color, Extent3d, LoadOp, StoreOp, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use glam::{Mat4, Quat, Vec2};

use crate::atlas_index::{SpriteAtlasIndex, SpriteNormalIndex};
use crate::gpu_cull::{MAX_PARAMS_SLOTS, PreparedGpuView, SpriteGpuCuller, SpriteGpuCullerResource};
use crate::gpu_table::{SpriteCullParams, SpriteGpuTable};
use crate::instance::SpriteInstance;
use crate::parallax::ParallaxOffset;
use crate::pipeline::SpriteTargetSpace;
use crate::render_feature::{motion, sprite_batch};
use crate::render_resources::SpriteRenderResources;
use crate::renderer::SpriteRenderer;
use crate::sort::{IsometricSort, YSort};
use crate::sprite_asset::{Sprite, SpriteAlphaEncoding, TextureAtlas};
use crate::view_uniform::SpriteViewBuffer;

fn render2d_shader_library() -> Arc<ShaderLibrary> {
    let backend = ShaderBackend::native_for_target_os(std::env::consts::OS);
    Arc::new(
        acacia_shader_aot::build_shader_library(
            &[
                ("acacia-render2d", crate::RENDER2D_SHADER_VARIANTS),
                ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
            ],
            &[backend],
        )
        .expect("build baked render2d shader library"),
    )
}

fn loaded<T: Asset>(id: AssetId, value: T) -> Handle<T> {
    let handle = Handle::new(id);
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, value);
    handle
}

fn make_atlas_texture(gpu: &GpuDevice, textures: &mut TextureStore) -> GpuTextureId {
    textures.create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8UnormSrgb,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        )
        .with_label("render2d.gpu_test.atlas"),
    )
}

fn sprite_world() -> World {
    let mut world = World::new();
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    world.register_component::<RenderLayers>("RenderLayers");
    world.register_component::<YSort>("YSort");
    world.register_component::<IsometricSort>("IsometricSort");
    world
}

fn make_sprite(atlas_id: AssetId, tex: GpuTextureId) -> Handle<Sprite> {
    let atlas = loaded(
        atlas_id,
        TextureAtlas {
            gpu_texture: Some(tex),
            width: 4,
            height: 4,
            alpha_mode: SpriteAlphaEncoding::Straight,
            ..Default::default()
        },
    );
    loaded(
        AssetId::new(),
        Sprite::from_atlas(
            atlas,
            Rect::from_min_max(Vec2::ZERO, Vec2::splat(4.0)),
            Vec2::splat(0.5),
            1.0,
        ),
    )
}

fn spawn_sprite(world: &mut World, sprite: Handle<Sprite>, position: Vec2) {
    let entity = world.spawn();
    world.add_component(entity, SpriteRenderer::new(sprite));
    world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(position)
            .with_local_rotation(0.0)
            .with_local_scale(Vec2::ONE)
            .to_world(),
    );
}

#[test]
fn ensure_buffers_allocates_double_sorted_instance_capacity() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();
    let mut textures = TextureStore::new();
    let resources = SpriteRenderResources::new(&gpu, &shaders, TextureFormat::Rgba8UnormSrgb, &mut textures)
        .expect("build sprite render resources");

    let mut culler = SpriteGpuCuller::default();
    let (buf, cap) = culler
        .ensure_sorted_instances_buffer(&gpu, &resources, 1)
        .expect("allocate sorted instance buffer");
    let expected = (cap * std::mem::size_of::<SpriteInstance>() * 2) as u64;
    assert_eq!(buf.size(), expected);
}

#[test]
fn ensure_params_bg0_wraps_eviction_cursor_modulo_slot_count() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();
    let mut textures = TextureStore::new();
    let resources = SpriteRenderResources::new(&gpu, &shaders, TextureFormat::Rgba8UnormSrgb, &mut textures)
        .expect("build sprite render resources");

    let mut culler = SpriteGpuCuller::default();
    culler
        .ensure_buffers(&gpu, &resources, 64, 16)
        .expect("allocate culler buffers");
    for i in 0..=MAX_PARAMS_SLOTS {
        let params = SpriteCullParams {
            viewport_min_x: i as f32,
            ..Default::default()
        };
        culler
            .ensure_params_bg0(&gpu, &resources, &params)
            .expect("create or reuse params bind group");
    }
    assert_eq!(culler.params_next_evict, 1);
}

#[test]
fn sprite_gpu_table_upload_increments_buffer_generation() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let tex = make_atlas_texture(&gpu, &mut textures);
    let atlas_id = AssetId::new();
    let sprite = make_sprite(atlas_id, tex);

    let mut world = sprite_world();
    spawn_sprite(&mut world, sprite.clone(), Vec2::ZERO);

    let mut table = SpriteGpuTable::new();
    let mut atlas_index = SpriteAtlasIndex::new();
    let mut normal_index = SpriteNormalIndex::new();
    table.sync_cpu(&mut world, &mut atlas_index, &mut normal_index, false);
    assert_eq!(table.gpu_buffer_generation(), 0);

    table.upload(&gpu).expect("initial sprite table upload");
    assert_eq!(table.gpu_buffer_generation(), 1);

    for i in 0..70 {
        spawn_sprite(&mut world, sprite.clone(), Vec2::new(i as f32, 0.0));
    }
    table.sync_cpu(&mut world, &mut atlas_index, &mut normal_index, false);
    table.upload(&gpu).expect("resized sprite table upload");
    assert_eq!(table.gpu_buffer_generation(), 2);
}

#[test]
fn sprite_render_resources_matches_format_and_exposes_bindless_pipeline() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();
    let mut textures = TextureStore::new();
    let resources = SpriteRenderResources::new(&gpu, &shaders, TextureFormat::Rgba8UnormSrgb, &mut textures)
        .expect("build sprite render resources");

    assert!(resources.matches(TextureFormat::Rgba8UnormSrgb));
    assert!(!resources.matches(TextureFormat::Rgba16Float));

    let pipelines = resources
        .pipelines(
            &gpu,
            Some(&shaders),
            TextureFormat::Rgba8UnormSrgb,
            1,
            None,
            SpriteTargetSpace::Display,
        )
        .expect("default sprite pipelines available");
    assert_eq!(
        pipelines.sprite_bindless(false).is_some(),
        resources.bindless_atlas_bgl.is_some()
    );
}

#[test]
fn submit_table_fallback_batches_adjacent_matching_sprites() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();
    let mut textures = TextureStore::new();
    let resources = SpriteRenderResources::new(&gpu, &shaders, TextureFormat::Rgba8UnormSrgb, &mut textures)
        .expect("build sprite render resources");
    let pipelines = resources
        .pipelines(
            &gpu,
            Some(&shaders),
            TextureFormat::Rgba8UnormSrgb,
            1,
            None,
            SpriteTargetSpace::Display,
        )
        .expect("default sprite pipelines available");
    let tex = make_atlas_texture(&gpu, &mut textures);
    let atlas_id = AssetId::new();
    let sprite = make_sprite(atlas_id, tex);

    let mut world = sprite_world();
    spawn_sprite(&mut world, sprite.clone(), Vec2::new(-1.0, 0.0));
    spawn_sprite(&mut world, sprite, Vec2::new(1.0, 0.0));

    let mut table = SpriteGpuTable::new();
    let mut atlas_index = SpriteAtlasIndex::new();
    let mut normal_index = SpriteNormalIndex::new();
    table.sync_cpu(&mut world, &mut atlas_index, &mut normal_index, false);

    let view_buffer = SpriteViewBuffer::new(&gpu, &resources.view_bgl).expect("create sprite view buffer");
    world.insert_resource(table);
    world.insert_resource(atlas_index);
    world.insert_resource(normal_index);
    world.insert_resource(view_buffer);

    let target_handle = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8UnormSrgb,
            TextureUsages::RENDER_ATTACHMENT,
        )
        .with_label("render2d.gpu_test.fallback_target"),
    );
    let target_view = textures.view(target_handle).expect("target view");
    let view = PreparedGpuView {
        gpu_indirect_ok: false,
        use_bindless: false,
        params: SpriteCullParams {
            cull_bounds: 0,
            culling_mask: u32::MAX,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("render2d.gpu_test.fallback"),
    });
    {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("render2d.gpu_test.fallback_pass"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: target_view,
                depth_slice: None,
                resolve_target: None,
                ops: AttachmentOps {
                    load: LoadOp::Clear(Color::TRANSPARENT),
                    store: StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        sprite_batch::submit_table_fallback(
            &world,
            &mut pass,
            &gpu,
            &textures,
            &resources,
            &pipelines,
            &view,
            &[],
            false,
            |_, _| {},
        );
    }
    let command_buffer = encoder.finish();
    let recorded = format!("{command_buffer:?}");
    assert_eq!(recorded.matches("DrawIndexed {").count(), 1);
    assert!(recorded.contains("instances: 0..2"));

    gpu.submit(command_buffer).expect("submit fallback draw");
    gpu.poll_wait().expect("wait for fallback draw");
}

#[test]
fn world_sprite_motion_pass_records_frame_and_draws() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipeline_cache = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let resources = SpriteRenderResources::new(&gpu, &shaders, TextureFormat::Rgba8UnormSrgb, &mut textures)
        .expect("build sprite render resources");
    let tex = make_atlas_texture(&gpu, &mut textures);
    let atlas_id = AssetId::new();
    let sprite = make_sprite(atlas_id, tex);

    let mut world = sprite_world();
    spawn_sprite(&mut world, sprite, Vec2::ZERO);

    let mut table = SpriteGpuTable::new();
    let mut atlas_index = SpriteAtlasIndex::new();
    let mut normal_index = SpriteNormalIndex::new();
    table.sync_cpu(&mut world, &mut atlas_index, &mut normal_index, false);

    let view_buffer = SpriteViewBuffer::new(&gpu, &resources.view_bgl).expect("create sprite view buffer");
    let culler_res = SpriteGpuCullerResource::new();
    culler_res.lock().set_prepared_view(PreparedGpuView {
        gpu_indirect_ok: false,
        use_bindless: false,
        params: SpriteCullParams {
            cull_bounds: 0,
            culling_mask: u32::MAX,
            ..Default::default()
        },
        ..Default::default()
    });

    let mut history_store = ViewHistoryStore::default();
    let key = ViewKey {
        camera: None,
        kind: None,
        target: ViewTarget::Frame(FrameTargetKind::GameView),
    };
    let shape = ViewShape {
        render_size: (16, 16),
        output_size: (16, 16),
        renderer: None,
    };
    let history = history_store.begin(key, shape, Some(Mat4::IDENTITY), &mut pool);
    let expected_frame = history.frame_index();
    let state_handle = history.state().clone();

    world.insert_resource(history);
    world.insert_resource(CurrentRenderView::new(
        None,
        RenderViewSpace::World3D,
        Mat4::IDENTITY,
        Quat::IDENTITY,
        None,
    ));
    world.insert_resource(CurrentRenderCameraOutput {
        clear_mode: CameraClearMode::SolidColor,
        clears_color: true,
        clears_depth: true,
        draws_sky: false,
        environment_effects: EnvironmentEffects::NONE,
        pre_exposure: 1.0,
        capture: false,
        motion_vectors: true,
        jitters: false,
    });
    world.insert_resource(resources);
    world.insert_resource(ShaderVariantCache::new(shaders));
    world.insert_resource(view_buffer);
    world.insert_resource(culler_res);
    world.insert_resource(table);
    world.insert_resource(atlas_index);
    world.insert_resource(normal_index);

    let depth_handle = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Depth32Float,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
        )
        .with_label("render2d.gpu_test.depth"),
    );
    let motion_handle = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            MOTION_FORMAT,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        )
        .with_label("render2d.gpu_test.motion"),
    );

    let mut graph = RhiRenderGraph::new(16, 16);
    graph.import_texture("depth", depth_handle);
    graph.import_texture(MOTION, motion_handle);
    motion::build(&mut graph, &world, Some(TextureFormat::Depth32Float), false);
    graph.set_output(MOTION);

    graph
        .execute_with_world(
            &gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipeline_cache,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("execute world sprite motion pass");

    let motion_state = state_handle
        .get::<Mutex<motion::SpriteMotionState>>()
        .expect("motion pass initialized view motion state");
    let guard = motion_state.lock().unwrap_or_else(PoisonError::into_inner);
    assert_eq!(guard.frame, Some(expected_frame));
}

mod filter_mode;
mod pixel_perfect;
