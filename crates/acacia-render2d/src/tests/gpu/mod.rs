use acacia_core::engine::ToScript;
use std::sync::{Arc, Mutex, PoisonError};

use acacia_core::{Asset, AssetId, Rect, ShaderBackend, Vector2, Vector4};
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
        crate::engine::sprite_from_atlas(
            atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(4.0)),
            Vec2::splat(0.5),
            1.0,
        ),
    )
}

fn spawn_sprite(world: &mut World, sprite: Handle<Sprite>, position: Vec2) {
    let entity = world.spawn();
    world.add_component(entity, crate::engine::sprite_renderer_from_handle(sprite));
    world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(0.0)
            .with_local_scale(Vector2::ONE)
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

#[test]
fn sliced_nine_patch_preserves_corners_stretches_center_and_mirrors_on_flip() {
    use crate::renderer::SpriteDrawMode;

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();

    // 3x3 atlas where every texel has a unique RGB color (row 0 = top, row 2 = bottom):
    // Top row:    [Red, Yellow, Magenta]
    // Middle row: [Cyan, Green, Blue]
    // Bottom row: [Orange, White, Purple]
    const RED: [u8; 4] = [255, 0, 0, 255];
    const YELLOW: [u8; 4] = [255, 255, 0, 255];
    const MAGENTA: [u8; 4] = [255, 0, 255, 255];
    const CYAN: [u8; 4] = [0, 255, 255, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const ORANGE: [u8; 4] = [255, 128, 0, 255];
    const WHITE: [u8; 4] = [255, 255, 255, 255];
    const PURPLE: [u8; 4] = [128, 0, 255, 255];
    let mut texels = Vec::with_capacity(3 * 3 * 4);
    for c in [RED, YELLOW, MAGENTA, CYAN, GREEN, BLUE, ORANGE, WHITE, PURPLE] {
        texels.extend_from_slice(&c);
    }

    let mut textures = TextureStore::new();
    let atlas = filter_mode::upload_rgba8_atlas(&gpu, &mut textures, 3, 3, &texels, acacia_core::FilterMode::Nearest);
    let mut inner = crate::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(3.0)),
        Vec2::splat(0.5),
        1.0,
    );
    inner.border = Some(Vector4::new(1.0, 1.0, 1.0, 1.0));
    let sprite = loaded(AssetId::new(), inner);

    let mut world = sprite_world();
    world.register_component::<crate::camera2d::Camera2D>("Camera2D");
    let e = world.spawn();
    // 12x8 world size centered on 16x16 target -> spans x in [2..14), y in [4..12) (top=4, bottom=11).
    world.add_component(
        e,
        crate::engine::sprite_renderer_from_handle(sprite)
            .with_draw_mode(SpriteDrawMode::Sliced)
            .with_size(Vector2::new(12.0, 8.0))
            .unwrap(),
    );
    world.add_component(e, WorldTransform2D::default());

    let pixels = filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, true);
    let px = |buf: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * 16 + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    };

    // Corners stay 1 px wide/tall (not stretched to 4x2.67 px).
    assert_eq!(px(&pixels, 2, 4), RED, "top-left corner (2, 4) must be RED");
    assert_eq!(
        px(&pixels, 3, 4),
        YELLOW,
        "top edge (3, 4) next to corner must be YELLOW"
    );
    assert_eq!(px(&pixels, 13, 4), MAGENTA, "top-right corner (13, 4) must be MAGENTA");
    assert_eq!(px(&pixels, 2, 5), CYAN, "left edge (2, 5) below corner must be CYAN");
    assert_eq!(px(&pixels, 8, 8), GREEN, "center (8, 8) must be GREEN");
    assert_eq!(px(&pixels, 13, 8), BLUE, "right edge (13, 8) must be BLUE");
    assert_eq!(px(&pixels, 2, 11), ORANGE, "bottom-left corner (2, 11) must be ORANGE");
    assert_eq!(px(&pixels, 8, 11), WHITE, "bottom edge (8, 11) must be WHITE");
    assert_eq!(
        px(&pixels, 13, 11),
        PURPLE,
        "bottom-right corner (13, 11) must be PURPLE"
    );

    // Flip X and Y: corners mirror to opposite sides while staying in the same [2..14) x [4..12) box.
    {
        let mut r = world.get_component_mut::<SpriteRenderer>(e).unwrap();
        r.set_flip_x(true);
        r.set_flip_y(true);
    }
    let flipped = filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, true);
    assert_eq!(px(&flipped, 2, 4), PURPLE, "flipped top-left corner must be PURPLE");
    assert_eq!(px(&flipped, 13, 4), ORANGE, "flipped top-right corner must be ORANGE");
    assert_eq!(
        px(&flipped, 2, 11),
        MAGENTA,
        "flipped bottom-left corner must be MAGENTA"
    );
    assert_eq!(px(&flipped, 13, 11), RED, "flipped bottom-right corner must be RED");
    assert_eq!(px(&flipped, 8, 8), GREEN, "flipped center stays GREEN");

    // Zero size emits zero pixels.
    world
        .get_component_mut::<SpriteRenderer>(e)
        .unwrap()
        .set_size(Vector2::new(0.0, 8.0))
        .unwrap();
    let empty = filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, true);
    let bg = px(&empty, 0, 0);
    assert_eq!(bg, [0, 0, 0, 255], "camera background clears to opaque black");
    assert_eq!(
        px(&empty, 2, 4),
        bg,
        "zero-width sliced sprite corner must draw nothing"
    );
    assert_eq!(
        px(&empty, 8, 8),
        bg,
        "zero-width sliced sprite center must draw nothing"
    );
}

#[test]
fn polygon_sprite_mesh_draws_silhouette_flips_interleaves_sort_order_and_caches_buffers() {
    use crate::polygon_mesh::SpritePolygonMeshCache;
    use crate::sprite_asset::SpriteMesh;
    use acacia_app::SortOrder;
    use acacia_loader::AssetEvent;

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();

    for allow_bindless in [true, false] {
        let mut textures = TextureStore::new();
        let green_texels = [0u8, 255, 0, 255].repeat(8 * 8);
        let white_texels = vec![255u8; 4 * 4 * 4];
        let poly_atlas = filter_mode::upload_rgba8_atlas(
            &gpu,
            &mut textures,
            8,
            8,
            &green_texels,
            acacia_core::FilterMode::Nearest,
        );
        let quad_atlas = filter_mode::upload_rgba8_atlas(
            &gpu,
            &mut textures,
            4,
            4,
            &white_texels,
            acacia_core::FilterMode::Nearest,
        );

        // Top-left right triangle in pixel coordinates (0,0)-(8,0)-(0,8):
        // covers upper-left half of the 8x8 sprite, leaving bottom-right half empty.
        let mut poly_inner = crate::engine::sprite_from_atlas(
            poly_atlas.clone(),
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(8.0)),
            Vec2::splat(0.5),
            1.0,
        );
        poly_inner.mesh = Some(SpriteMesh {
            vertices: vec![Vec2::new(0.0, 0.0), Vec2::new(8.0, 0.0), Vec2::new(0.0, 8.0)],
            uvs: vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)],
            indices: vec![0, 1, 2],
        });
        let poly_sprite = loaded(AssetId::new(), poly_inner);
        let quad_sprite = loaded(
            AssetId::new(),
            crate::engine::sprite_from_atlas(
                quad_atlas,
                Rect::from_min_max(Vector2::ZERO, Vector2::splat(4.0)),
                Vec2::splat(0.5),
                1.0,
            ),
        );

        let mut world = sprite_world();
        world.register_component::<crate::camera2d::Camera2D>("Camera2D");
        world.register_event::<AssetEvent>();

        // Back quad (Blue, sort_order = -1) covers full 16x16 viewport.
        let back = world.spawn();
        world.add_component(
            back,
            crate::engine::sprite_renderer_from_handle(quad_sprite.clone())
                .with_color(acacia_core::Color::new(0.0, 0.0, 1.0, 1.0))
                .with_sort_order(SortOrder::new(-1)),
        );
        world.add_component(
            back,
            acacia_ecs::Transform2D::identity()
                .with_local_scale(Vector2::splat(4.0))
                .to_world(),
        );

        // Middle polygon sprite (Green, sort_order = 0) centered on 16x16 -> x in [4..12), y in [4..12).
        let poly = world.spawn();
        world.add_component(
            poly,
            crate::engine::sprite_renderer_from_handle(poly_sprite.clone()).with_sort_order(SortOrder::new(0)),
        );
        world.add_component(poly, WorldTransform2D::default());

        // Front small quad (Red, sort_order = +1) overlapping top-left corner
        // at world (-3, 3) -> screen x in [3..7), y in [3..7).
        let front = world.spawn();
        world.add_component(
            front,
            crate::engine::sprite_renderer_from_handle(quad_sprite)
                .with_color(acacia_core::Color::new(1.0, 0.0, 0.0, 1.0))
                .with_sort_order(SortOrder::new(1)),
        );
        world.add_component(
            front,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(-3.0, 3.0))
                .with_local_scale(Vector2::splat(0.5))
                .to_world(),
        );

        let px = |buf: &[u8], x: u32, y: u32| -> [u8; 4] {
            let i = ((y * 16 + x) * 4) as usize;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };

        let frame1 =
            filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, allow_bindless);
        assert_eq!(
            px(&frame1, 5, 5),
            [255, 0, 0, 255],
            "bindless={allow_bindless}: front Red quad (order 1) must draw over polygon sprite (order 0)"
        );
        assert_eq!(
            px(&frame1, 7, 5),
            [0, 255, 0, 255],
            "bindless={allow_bindless}: upper-left polygon interior must draw Green over back Blue quad"
        );
        assert_eq!(
            px(&frame1, 10, 10),
            [0, 0, 255, 255],
            "bindless={allow_bindless}: bottom-right outside triangle must expose back Blue quad"
        );
        assert_eq!(
            world.resource::<SpritePolygonMeshCache>().upload_count(),
            1,
            "first frame uploads polygon mesh buffers once"
        );
        assert_eq!(
            world.resource::<SpritePolygonMeshCache>().len(),
            1,
            "cache retains exactly one polygon mesh entry"
        );

        // Steady-state second frame must reuse cached GPU mesh buffers with zero re-uploads.
        let _frame2 =
            filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, allow_bindless);
        assert_eq!(
            world.resource::<SpritePolygonMeshCache>().upload_count(),
            1,
            "steady-state frame must not re-upload polygon mesh buffers"
        );

        // Flip X on polygon sprite: triangle silhouette mirrors to top-right half; bottom-left exposes Blue.
        world
            .get_component_mut::<SpriteRenderer>(poly)
            .unwrap()
            .set_flip_x(true);
        let flipped =
            filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, allow_bindless);
        assert_eq!(
            px(&flipped, 10, 5),
            [0, 255, 0, 255],
            "bindless={allow_bindless}: flip_x polygon must fill top-right triangle Green"
        );
        assert_eq!(
            px(&flipped, 5, 10),
            [0, 0, 255, 255],
            "bindless={allow_bindless}: flip_x polygon bottom-left must expose back Blue quad"
        );

        // AssetEvent::Reloaded invalidates the cached mesh and triggers one re-upload.
        let mut reloaded = (*poly_sprite.get().unwrap()).clone();
        reloaded.mesh = Some(SpriteMesh {
            vertices: vec![Vec2::new(0.0, 8.0), Vec2::new(8.0, 8.0), Vec2::new(8.0, 0.0)],
            uvs: vec![Vec2::new(0.0, 1.0), Vec2::new(1.0, 1.0), Vec2::new(1.0, 0.0)],
            indices: vec![0, 1, 2],
        });
        acacia_loader::engine::handle_reload_with(&poly_sprite, reloaded);
        world.send_event(AssetEvent::Reloaded { id: poly_sprite.id() });
        world.swap_events();
        let _after_reload =
            filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, allow_bindless);
        assert_eq!(
            world.resource::<SpritePolygonMeshCache>().upload_count(),
            2,
            "AssetEvent::Reloaded must invalidate and re-upload polygon mesh buffer once"
        );
    }
}

#[cfg(feature = "lighting-2d")]
#[test]
fn lit_polygon_sprite_writes_color_and_normal_mrt_targets() {
    use crate::frame_prep::SpriteNormalMapBindings;
    use crate::pipeline::SPRITE_NORMAL_FORMAT;
    use crate::sprite_asset::SpriteMesh;

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();
    let mut textures = TextureStore::new();
    let resources = SpriteRenderResources::new(&gpu, &shaders, TextureFormat::Rgba8Unorm, &mut textures)
        .expect("build lit sprite render resources");
    let pipelines = resources
        .pipelines(
            &gpu,
            Some(&shaders),
            TextureFormat::Rgba8Unorm,
            1,
            None,
            SpriteTargetSpace::Linear,
        )
        .expect("lit sprite pipelines");

    let mk_tex = |textures: &mut TextureStore, w, h, fmt, usage, label| {
        textures.create(
            &gpu,
            &TextureDescriptor::new(
                Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                fmt,
                usage,
            )
            .with_label(label),
        )
    };
    let normal_tex = mk_tex(
        &mut textures,
        4,
        4,
        TextureFormat::Rgba8Unorm,
        TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        "render2d.gpu_test.lit_poly_normal",
    );
    textures
        .write(
            &gpu,
            normal_tex,
            &[255u8, 128, 128, 255].repeat(16),
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(16),
                rows_per_image: Some(4),
            },
            Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
        )
        .expect("write lit poly normal map");
    let normal_id = AssetId::new();
    let atlas = filter_mode::upload_rgba8_atlas(
        &gpu,
        &mut textures,
        8,
        8,
        &[255u8; 8 * 8 * 4],
        acacia_core::FilterMode::Linear,
    );
    let mut inner = crate::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(8.0)),
        Vec2::splat(0.5),
        1.0,
    );
    inner.normal_map = Some(Handle::new(normal_id));
    inner.mesh = Some(SpriteMesh {
        vertices: vec![Vec2::new(0.0, 0.0), Vec2::new(8.0, 0.0), Vec2::new(0.0, 8.0)],
        uvs: vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)],
        indices: vec![0, 1, 2],
    });
    let sprite = loaded(AssetId::new(), inner);

    let mut world = sprite_world();
    world.register_component::<crate::camera2d::Camera2D>("Camera2D");
    let mut bindings = SpriteNormalMapBindings::new();
    bindings.insert(normal_id, normal_tex);
    world.insert_resource(bindings);
    let e = world.spawn();
    world.add_component(
        e,
        crate::engine::sprite_renderer_from_handle(sprite).with_filter_mode(Some(acacia_core::FilterMode::Nearest)),
    );
    world.add_component(e, WorldTransform2D::default());
    let cam = world.spawn();
    world.add_component(cam, crate::camera2d::Camera2D::default());
    world.add_component(cam, WorldTransform2D::default());
    world.insert_resource(gpu.clone());
    world.insert_resource(crate::camera2d::ScreenSize::new(16, 16));
    world.insert_resource(crate::units::PixelsPerUnit::new(1.0));
    world.insert_resource(resources);
    crate::view_uniform::prepare_sprite_view_uniform_system(&mut world);
    crate::frame_prep::prepare_sprite_frame_system(&mut world);

    let color_target = mk_tex(
        &mut textures,
        16,
        16,
        TextureFormat::Rgba8Unorm,
        TextureUsages::RENDER_ATTACHMENT,
        "render2d.gpu_test.lit_poly_color",
    );
    let normal_target = mk_tex(
        &mut textures,
        16,
        16,
        SPRITE_NORMAL_FORMAT,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        "render2d.gpu_test.lit_poly_normal_target",
    );
    let params = SpriteCullParams {
        cull_bounds: 0,
        culling_mask: u32::MAX,
        ..Default::default()
    };
    let poly_draws = world.resource::<SpriteGpuTable>().cull_and_sort_polygons(&params);
    assert_eq!(poly_draws.len(), 1);
    let poly_buf = world
        .resource::<SpriteGpuCullerResource>()
        .lock()
        .ensure_polygon_instances_buffer(&gpu, &poly_draws)
        .expect("upload lit poly instances")
        .expect("poly instances buffer present");

    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("render2d.gpu_test.lit_poly"),
    });
    {
        let res = world.resource::<SpriteRenderResources>();
        let clear = AttachmentOps {
            load: LoadOp::Clear(Color::TRANSPARENT),
            store: StoreOp::Store,
        };
        let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("render2d.gpu_test.lit_poly_pass"),
            color_attachments: &[
                Some(RenderPassColorAttachment {
                    view: textures.view(color_target).unwrap(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: clear,
                }),
                Some(RenderPassColorAttachment {
                    view: textures.view(normal_target).unwrap(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: clear,
                }),
            ],
            ..Default::default()
        });
        sprite_batch::submit_polygon_sprite_draw(
            &world,
            &mut rpass,
            &gpu,
            &textures,
            &res,
            &pipelines,
            &poly_buf,
            &poly_draws[0],
            0,
            true,
            None,
        );
    }
    let staging = gpu
        .create_buffer(&acacia_rhi::BufferDescriptor::labeled(
            "render2d.gpu_test.lit_poly_normal_readback",
            256 * 16,
            acacia_rhi::BufferUsages::MAP_READ | acacia_rhi::BufferUsages::COPY_DST,
        ))
        .expect("create lit poly staging");
    encoder.copy_texture_to_buffer(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: textures.texture(normal_target).unwrap(),
            mip_level: 0,
            origin: acacia_rhi::Origin3d::default(),
            aspect: acacia_rhi::TextureAspect::All,
        },
        acacia_gpu::api::TexelCopyBufferInfo {
            buffer: &staging,
            layout: acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: Some(16),
            },
        },
        Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish()).expect("submit lit poly pass");
    let raw = filter_mode::block_on_gpu(&gpu, gpu.read_buffer(&staging, 0..(256 * 16), None)).expect("read lit poly");
    let normal_x = |x: u32, y: u32| -> f32 {
        let i = ((y * 256) + x * 8) as usize;
        half::f16::from_le_bytes([raw[i], raw[i + 1]]).to_f32()
    };
    assert!(
        normal_x(5, 5) > 0.95,
        "inside triangle must write +X normal, got {}",
        normal_x(5, 5)
    );
    assert!(
        normal_x(10, 10).abs() < 0.01,
        "outside triangle must stay 0, got {}",
        normal_x(10, 10)
    );
}

mod filter_mode;
mod pixel_perfect;
mod sorting_group;
mod sprite_mask;
