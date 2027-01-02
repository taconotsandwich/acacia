use super::*;
use crate::pipeline::{
    SpriteTargetSpace, compile_sprite_shader, create_sprite_fill_pipeline_with_depth_stencil,
    sprite_stencil_depth_state,
};
use crate::renderer::SpriteDrawMode;
use crate::sorting_group::SortingGroup;
use crate::sprite_asset::SpriteMesh;
use crate::sprite_mask::{SpriteMask, SpriteMaskInteraction};
use crate::{RenderDraw2D, RenderDrawContributor2D, RenderDrawRegistry2D, RenderPassTarget2D};
use acacia_app::{SortLayer, SortOrder};
use acacia_core::{Vector2, Vector4};
use acacia_ecs::Parent;
use acacia_gpu::api::RenderPass;

pub(super) fn mask_world() -> World {
    let mut world = sprite_world();
    world.register_component::<crate::camera2d::Camera2D>("Camera2D");
    world.register_component::<SortingGroup>("SortingGroup");
    world.register_component::<SpriteMask>("SpriteMask");
    world.register_component::<Parent>("Parent");
    world.register_component::<acacia_ecs::Children>("Children");
    world
}

pub(super) fn solid_sprite(gpu: &GpuDevice, textures: &mut TextureStore, rgba: [u8; 4], size: u32) -> Handle<Sprite> {
    let texels = rgba.repeat((size * size) as usize);
    let atlas = filter_mode::upload_rgba8_atlas(gpu, textures, size, size, &texels, acacia_core::FilterMode::Nearest);
    loaded(
        AssetId::new(),
        crate::engine::sprite_from_atlas(
            atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(size as f32)),
            Vec2::splat(0.5),
            1.0,
        ),
    )
}

pub(super) fn pixel_at(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

#[test]
fn sprite_mask_visible_inside_and_outside_with_and_without_mask() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();

    for allow_bindless in [true, false] {
        // 1. Without any active SpriteMask: VisibleInsideMask is hidden, VisibleOutsideMask & None are visible.
        {
            let mut textures = TextureStore::new();
            let mut world = mask_world();
            let green = solid_sprite(&gpu, &mut textures, [0, 255, 0, 255], 4);
            let blue = solid_sprite(&gpu, &mut textures, [0, 0, 255, 255], 4);
            let red = solid_sprite(&gpu, &mut textures, [255, 0, 0, 255], 4);

            let inside = world.spawn();
            world.add_component(
                inside,
                crate::engine::sprite_renderer_from_handle(green)
                    .with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask),
            );
            world.add_component(
                inside,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(-4.0, 0.0))
                    .to_world(),
            );

            let outside = world.spawn();
            world.add_component(
                outside,
                crate::engine::sprite_renderer_from_handle(blue)
                    .with_mask_interaction(SpriteMaskInteraction::VisibleOutsideMask),
            );
            world.add_component(
                outside,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(4.0, 0.0))
                    .to_world(),
            );

            let unmasked = world.spawn();
            world.add_component(unmasked, crate::engine::sprite_renderer_from_handle(red));
            world.add_component(
                unmasked,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(0.0, -6.0))
                    .to_world(),
            );

            let pixels =
                filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, allow_bindless);
            assert_eq!(
                pixel_at(&pixels, 16, 4, 8),
                [0, 0, 0, 255],
                "bindless={allow_bindless}: VisibleInsideMask sprite with no active SpriteMask must stay hidden"
            );
            assert_eq!(
                pixel_at(&pixels, 16, 12, 8),
                [0, 0, 255, 255],
                "bindless={allow_bindless}: VisibleOutsideMask sprite with no active SpriteMask must remain visible"
            );
            assert_eq!(
                pixel_at(&pixels, 16, 8, 14),
                [255, 0, 0, 255],
                "bindless={allow_bindless}: MaskInteraction::None sprite must stay visible"
            );
        }

        // 2. With a center SpriteMask covering x in [4..12): inside shows only in center, outside only on sides.
        {
            let mut textures = TextureStore::new();
            let mut world = mask_world();
            let mask_sprite = solid_sprite(&gpu, &mut textures, [255, 255, 255, 255], 8);
            let green = solid_sprite(&gpu, &mut textures, [0, 255, 0, 255], 16);
            let blue = solid_sprite(&gpu, &mut textures, [0, 0, 255, 255], 16);

            let mask = world.spawn();
            world.add_component(mask, crate::engine::sprite_mask_from_handle(mask_sprite));
            world.add_component(
                mask,
                acacia_ecs::Transform2D::identity()
                    .with_local_scale(Vector2::new(1.0, 2.0))
                    .to_world(),
            );

            // Top band (world y = +4 -> screen y = 4): VisibleInsideMask green spanning full width.
            let inside = world.spawn();
            world.add_component(
                inside,
                crate::engine::sprite_renderer_from_handle(green)
                    .with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask),
            );
            world.add_component(
                inside,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(0.0, 4.0))
                    .with_local_scale(Vector2::new(1.0, 0.5))
                    .to_world(),
            );

            // Bottom band (world y = -4 -> screen y = 12): VisibleOutsideMask blue spanning full width.
            let outside = world.spawn();
            world.add_component(
                outside,
                crate::engine::sprite_renderer_from_handle(blue)
                    .with_mask_interaction(SpriteMaskInteraction::VisibleOutsideMask),
            );
            world.add_component(
                outside,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(0.0, -4.0))
                    .with_local_scale(Vector2::new(1.0, 0.5))
                    .to_world(),
            );

            let pixels =
                filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, allow_bindless);
            assert_eq!(pixel_at(&pixels, 16, 2, 4), [0, 0, 0, 255], "inside masked out left");
            assert_eq!(pixel_at(&pixels, 16, 8, 4), [0, 255, 0, 255], "inside revealed center");
            assert_eq!(pixel_at(&pixels, 16, 14, 4), [0, 0, 0, 255], "inside masked out right");
            assert_eq!(pixel_at(&pixels, 16, 2, 12), [0, 0, 255, 255], "outside visible left");
            assert_eq!(pixel_at(&pixels, 16, 8, 12), [0, 0, 0, 255], "outside cut out center");
            assert_eq!(pixel_at(&pixels, 16, 14, 12), [0, 0, 255, 255], "outside visible right");
        }
    }
}

#[test]
fn sprite_mask_alpha_cutoff_filters_semitransparent_texels() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();

    // 12x4 mask texture: x in [0..4) alpha=0, x in [4..8) alpha=128 (~0.502), x in [8..12) alpha=255.
    let mut mask_texels = Vec::with_capacity(12 * 4 * 4);
    for _y in 0..4 {
        for x in 0..12 {
            let a = if x < 4 {
                0
            } else if x < 8 {
                128
            } else {
                255
            };
            mask_texels.extend_from_slice(&[255, 255, 255, a]);
        }
    }

    for (cutoff, expect_mid_visible) in [(0.0_f32, true), (0.5_f32, true), (0.75_f32, false), (1.0_f32, false)] {
        let mut textures = TextureStore::new();
        let mut world = mask_world();
        let mask_atlas = filter_mode::upload_rgba8_atlas(
            &gpu,
            &mut textures,
            12,
            4,
            &mask_texels,
            acacia_core::FilterMode::Nearest,
        );
        let mask_sprite = loaded(
            AssetId::new(),
            crate::engine::sprite_from_atlas(
                mask_atlas,
                Rect::from_min_max(Vector2::ZERO, Vector2::new(12.0, 4.0)),
                Vec2::splat(0.5),
                1.0,
            ),
        );
        let green = solid_sprite(&gpu, &mut textures, [0, 255, 0, 255], 12);

        let mask = world.spawn();
        world.add_component(
            mask,
            crate::engine::sprite_mask_from_handle(mask_sprite)
                .with_alpha_cutoff(cutoff)
                .expect("valid cutoff"),
        );
        world.add_component(mask, acacia_ecs::Transform2D::identity().to_world());

        let target = world.spawn();
        world.add_component(
            target,
            crate::engine::sprite_renderer_from_handle(green)
                .with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask),
        );
        world.add_component(target, acacia_ecs::Transform2D::identity().to_world());

        let pixels = filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 12, 4, true);
        assert_eq!(
            pixel_at(&pixels, 12, 2, 2),
            [0, 0, 0, 255],
            "cutoff={cutoff}: alpha=0 strip must always discard"
        );
        let expected_mid = if expect_mid_visible {
            [0, 255, 0, 255]
        } else {
            [0, 0, 0, 255]
        };
        assert_eq!(
            pixel_at(&pixels, 12, 6, 2),
            expected_mid,
            "cutoff={cutoff}: alpha=128 strip visibility mismatch"
        );
        assert_eq!(
            pixel_at(&pixels, 12, 10, 2),
            [0, 255, 0, 255],
            "cutoff={cutoff}: alpha=255 strip must always pass"
        );
    }
}

#[test]
fn sprite_mask_custom_range_and_overlapping_ref_counting() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();

    // 1. Custom range [order 1 ..= order 2] reveals middle sprite while bg (order 0) and fg (order 3) stay hidden.
    {
        let mut textures = TextureStore::new();
        let mut world = mask_world();
        let white = solid_sprite(&gpu, &mut textures, [255, 255, 255, 255], 24);
        let red = solid_sprite(&gpu, &mut textures, [255, 0, 0, 255], 6);
        let green = solid_sprite(&gpu, &mut textures, [0, 255, 0, 255], 6);
        let blue = solid_sprite(&gpu, &mut textures, [0, 0, 255, 255], 6);

        let mask = world.spawn();
        world.add_component(
            mask,
            crate::engine::sprite_mask_from_handle(white)
                .with_is_custom_range_active(true)
                .with_back_sort_layer(SortLayer::new(0))
                .with_back_sort_order(SortOrder::new(1))
                .with_front_sort_layer(SortLayer::new(0))
                .with_front_sort_order(SortOrder::new(2)),
        );
        world.add_component(mask, acacia_ecs::Transform2D::identity().to_world());

        for (sprite, x, order) in [(red, -8.0_f32, 0_i16), (green, 0.0, 1), (blue, 8.0, 3)] {
            let e = world.spawn();
            world.add_component(
                e,
                crate::engine::sprite_renderer_from_handle(sprite)
                    .with_sort_order(SortOrder::new(order))
                    .with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask),
            );
            world.add_component(
                e,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(x, 0.0))
                    .to_world(),
            );
        }

        let pixels = filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 24, 8, true);
        assert_eq!(pixel_at(&pixels, 24, 4, 4), [0, 0, 0, 255], "bg order 0 before range");
        assert_eq!(
            pixel_at(&pixels, 24, 12, 4),
            [0, 255, 0, 255],
            "mid order 1 inside range"
        );
        assert_eq!(pixel_at(&pixels, 24, 20, 4), [0, 0, 0, 255], "fg order 3 after range");
    }

    // 2. Overlapping masks ref-count via IncrementClamp / DecrementClamp.
    // Mask A covers x in [0..16) for [order 1..=2]; Mask B covers x in [8..24) for [order 1..=4].
    // Sprite at order 3: left (x=4) hidden (1->0), overlap (x=12) visible (2->1), right (x=20) visible (1).
    {
        let mut textures = TextureStore::new();
        let mut world = mask_world();
        let mask_tex = solid_sprite(&gpu, &mut textures, [255, 255, 255, 255], 16);
        let green = solid_sprite(&gpu, &mut textures, [0, 255, 0, 255], 24);

        let mask_a = world.spawn();
        world.add_component(
            mask_a,
            crate::engine::sprite_mask_from_handle(mask_tex.clone())
                .with_is_custom_range_active(true)
                .with_back_sort_order(SortOrder::new(1))
                .with_front_sort_order(SortOrder::new(2)),
        );
        world.add_component(
            mask_a,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(-4.0, 0.0))
                .to_world(),
        );

        let mask_b = world.spawn();
        world.add_component(
            mask_b,
            crate::engine::sprite_mask_from_handle(mask_tex)
                .with_is_custom_range_active(true)
                .with_back_sort_order(SortOrder::new(1))
                .with_front_sort_order(SortOrder::new(4)),
        );
        world.add_component(
            mask_b,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(4.0, 0.0))
                .to_world(),
        );

        let sprite = world.spawn();
        world.add_component(
            sprite,
            crate::engine::sprite_renderer_from_handle(green)
                .with_sort_order(SortOrder::new(3))
                .with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask),
        );
        world.add_component(sprite, acacia_ecs::Transform2D::identity().to_world());

        let pixels = filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 24, 8, true);
        assert_eq!(
            pixel_at(&pixels, 24, 4, 4),
            [0, 0, 0, 255],
            "mask A decremented left to 0"
        );
        assert_eq!(
            pixel_at(&pixels, 24, 12, 4),
            [0, 255, 0, 255],
            "overlap ref-count stayed 1 after mask A decremented"
        );
        assert_eq!(
            pixel_at(&pixels, 24, 20, 4),
            [0, 255, 0, 255],
            "mask B still active right"
        );
    }
}

#[cfg(feature = "lighting-2d")]
#[test]
fn sprite_mask_with_lighting_2d_mrt() {
    use crate::SPRITE_NORMAL_TARGET;
    use crate::camera2d::{Camera2D, ScreenSize};
    use crate::frame_prep::SpriteNormalMapBindings;
    use crate::pipeline::SPRITE_NORMAL_FORMAT;
    use crate::units::PixelsPerUnit;
    use acacia_render::target_settings::RenderTargetSettings;
    use acacia_render::{FRAME_TARGET_GRAPH_OUTPUT, FrameTarget};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();

    let mut textures = TextureStore::new();
    let mut world = mask_world();
    world.insert_resource(acacia_light2d::LightActive2D);

    let normal_tex = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        )
        .with_label("render2d.gpu_test.mask_lit_normal"),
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
        .expect("write normal texels");
    let normal_id = AssetId::new();
    let mut bindings = SpriteNormalMapBindings::new();
    bindings.insert(normal_id, normal_tex);
    world.insert_resource(bindings);

    let mask_sprite = solid_sprite(&gpu, &mut textures, [255, 255, 255, 255], 8);
    let green_atlas = filter_mode::upload_rgba8_atlas(
        &gpu,
        &mut textures,
        16,
        16,
        &[0u8, 255, 0, 255].repeat(16 * 16),
        acacia_core::FilterMode::Nearest,
    );
    let mut green_inner = crate::engine::sprite_from_atlas(
        green_atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
        Vec2::splat(0.5),
        1.0,
    );
    green_inner.normal_map = Some(Handle::new(normal_id));
    let green = loaded(AssetId::new(), green_inner);

    let mask = world.spawn();
    world.add_component(mask, crate::engine::sprite_mask_from_handle(mask_sprite));
    world.add_component(mask, acacia_ecs::Transform2D::identity().to_world());

    let lit_masked = world.spawn();
    world.add_component(
        lit_masked,
        crate::engine::sprite_renderer_from_handle(green)
            .with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask),
    );
    world.add_component(lit_masked, acacia_ecs::Transform2D::identity().to_world());

    let cam = world.spawn();
    world.add_component(cam, Camera2D::default());
    world.add_component(cam, WorldTransform2D::default());

    world.insert_resource(gpu.clone());
    world.insert_resource(ScreenSize::new(16, 16));
    world.insert_resource(PixelsPerUnit::new(1.0));
    world.insert_resource(ShaderVariantCache::new(Arc::clone(&shaders)));
    world.insert_resource(RenderTargetSettings::default());
    let resources = SpriteRenderResources::new(&gpu, &shaders, TextureFormat::Rgba8UnormSrgb, &mut textures)
        .expect("build lit sprite render resources");
    world.insert_resource(resources);

    let color_target = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8UnormSrgb,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        )
        .with_label("render2d.gpu_test.mask_lit_color"),
    );
    let normal_target = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            SPRITE_NORMAL_FORMAT,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        )
        .with_label("render2d.gpu_test.mask_lit_normal_target"),
    );
    world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        color_target,
        16,
        16,
        TextureFormat::Rgba8UnormSrgb,
    ));

    crate::view_uniform::prepare_sprite_view_uniform_system(&mut world);
    crate::frame_prep::prepare_sprite_frame_system(&mut world);

    let mut graph = RhiRenderGraph::new(16, 16);
    graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, color_target);
    graph.import_texture(SPRITE_NORMAL_TARGET, normal_target);
    acacia_render::engine::run_feature_passes(&crate::AcaciaSpritesFeature::default(), &mut graph, &world);
    let has_shadow = graph.has_resource(acacia_light2d::SHADOW_MAP_2D_NAME);
    graph.add_pass("consume_lit_mrt", move |builder| {
        if has_shadow {
            builder.read(acacia_light2d::SHADOW_MAP_2D_NAME);
        }
        builder.read(SPRITE_NORMAL_TARGET);
        builder.read(FRAME_TARGET_GRAPH_OUTPUT);
        builder.write_color("sink", TextureFormat::Rgba8UnormSrgb);
    });
    graph.set_output("sink");

    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let mut buffers = BufferStore::new();
    let pipeline_cache = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();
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
        .expect("execute lit MRT sprite mask pass");

    let color_pixels = filter_mode::block_on_gpu(
        &gpu,
        acacia_gpu::read_texture_rgba8(&gpu, textures.texture(color_target).expect("color target"), 16, 16),
    );
    assert_eq!(
        pixel_at(&color_pixels, 16, 2, 8),
        [0, 0, 0, 0],
        "lit MRT color masked out outside"
    );
    assert_eq!(
        pixel_at(&color_pixels, 16, 8, 8),
        [0, 255, 0, 255],
        "lit MRT color revealed inside"
    );

    // Read back Rgba16Float sprite_normal target and verify normal is written ONLY inside the mask.
    let staging = gpu
        .create_buffer(&acacia_rhi::BufferDescriptor::labeled(
            "render2d.gpu_test.mask_lit_normal_readback",
            256 * 16,
            acacia_rhi::BufferUsages::MAP_READ | acacia_rhi::BufferUsages::COPY_DST,
        ))
        .expect("create staging");
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("render2d.gpu_test.mask_lit_normal_copy"),
    });
    encoder.copy_texture_to_buffer(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: textures.texture(normal_target).expect("normal target"),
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
    gpu.submit(encoder.finish()).expect("submit normal readback");
    let raw = filter_mode::block_on_gpu(&gpu, gpu.read_buffer(&staging, 0..(256 * 16), None)).expect("read normals");
    let normal_x = |x: u32, y: u32| -> f32 {
        let i = ((y * 256) + x * 8) as usize;
        half::f16::from_le_bytes([raw[i], raw[i + 1]]).to_f32()
    };
    assert!(
        normal_x(2, 8).abs() < 0.01,
        "lit MRT normal outside mask must stay 0, got {}",
        normal_x(2, 8)
    );
    assert!(
        normal_x(8, 8) > 0.95,
        "lit MRT normal inside mask must write +X normal, got {}",
        normal_x(8, 8)
    );
}

fn collect_fullscreen_stencil_draw(_world: &World, out: &mut Vec<RenderDraw2D>) {
    let sort_key = acacia_render::sort_key::encode(SortLayer::new(0), true, SortOrder::new(1), 0.0, 0, 0);
    out.push(RenderDraw2D::new(sort_key, 0).with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask));
}

fn submit_fullscreen_stencil_draw<'pass>(
    _world: &World,
    pass: &mut RenderPass<'pass>,
    gpu: &GpuDevice,
    _textures: &TextureStore,
    _item_index: usize,
    target: RenderPassTarget2D,
) {
    assert_eq!(target.stencil_format, Some(crate::SPRITE_STENCIL_FORMAT));
    assert_eq!(target.mask_interaction, SpriteMaskInteraction::VisibleInsideMask);
    let shaders = render2d_shader_library();
    let shader = compile_sprite_shader(
        gpu,
        &shaders,
        target.color_format,
        SpriteAlphaEncoding::Premultiplied,
        SpriteTargetSpace::Display,
    )
    .expect("compile sprite shader");
    let pipeline = create_sprite_fill_pipeline_with_depth_stencil(
        gpu,
        &shader,
        target.color_format,
        target.sample_count,
        sprite_stencil_depth_state(target.stencil_format, target.mask_interaction),
        target.lit,
    )
    .expect("contributor stencil pipeline");
    pass.set_pipeline(&pipeline);
    pass.set_blend_constant(acacia_rhi::Color {
        r: 1.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    });
    pass.draw(0..3, 0..1);
}

#[test]
fn sprite_mask_sliced_tiled_polygon_and_contributor() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();

    // 1. Sliced, Tiled, and polygon SpriteMesh masked by a polygon SpriteMesh SpriteMask.
    {
        let mut textures = TextureStore::new();
        let mut world = mask_world();

        // Top-left triangle polygon mask covering 16x16: vertices (0,0)-(16,0)-(0,16) in top-down pixel space.
        // Pixel (3,3) is inside triangle; pixel (13,13) is outside triangle.
        let white_atlas = filter_mode::upload_rgba8_atlas(
            &gpu,
            &mut textures,
            16,
            16,
            &[255u8; 16 * 16 * 4],
            acacia_core::FilterMode::Nearest,
        );
        let mut poly_mask_inner = crate::engine::sprite_from_atlas(
            white_atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
            Vec2::splat(0.5),
            1.0,
        );
        poly_mask_inner.mesh = Some(SpriteMesh {
            vertices: vec![Vec2::new(0.0, 0.0), Vec2::new(16.0, 0.0), Vec2::new(0.0, 16.0)],
            uvs: vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)],
            indices: vec![0, 1, 2],
        });
        let poly_mask = loaded(AssetId::new(), poly_mask_inner);

        let green_atlas = filter_mode::upload_rgba8_atlas(
            &gpu,
            &mut textures,
            4,
            4,
            &[0u8, 255, 0, 255].repeat(16),
            acacia_core::FilterMode::Nearest,
        );
        let mut bordered_green = crate::engine::sprite_from_atlas(
            green_atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(4.0)),
            Vec2::splat(0.5),
            1.0,
        );
        bordered_green.border = Some(Vector4::splat(1.0));
        let bordered_sprite = loaded(AssetId::new(), bordered_green);

        let blue_atlas = filter_mode::upload_rgba8_atlas(
            &gpu,
            &mut textures,
            16,
            16,
            &[0u8, 0, 255, 255].repeat(16 * 16),
            acacia_core::FilterMode::Nearest,
        );
        let mut poly_blue_inner = crate::engine::sprite_from_atlas(
            blue_atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
            Vec2::splat(0.5),
            1.0,
        );
        poly_blue_inner.mesh = Some(SpriteMesh {
            vertices: vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(16.0, 0.0),
                Vec2::new(16.0, 16.0),
                Vec2::new(0.0, 16.0),
            ],
            uvs: vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(1.0, 0.0),
                Vec2::new(1.0, 1.0),
                Vec2::new(0.0, 1.0),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
        });
        let poly_blue = loaded(AssetId::new(), poly_blue_inner);

        let mask = world.spawn();
        world.add_component(mask, crate::engine::sprite_mask_from_handle(poly_mask));
        world.add_component(mask, acacia_ecs::Transform2D::identity().to_world());

        // Sliced sprite (order 0) covers full 16x16.
        let sliced = world.spawn();
        world.add_component(
            sliced,
            crate::engine::sprite_renderer_from_handle(bordered_sprite.clone())
                .with_draw_mode(SpriteDrawMode::Sliced)
                .with_size(Vector2::splat(16.0))
                .expect("size")
                .with_sort_order(SortOrder::new(0))
                .with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask),
        );
        world.add_component(sliced, acacia_ecs::Transform2D::identity().to_world());

        // Tiled sprite (order 1) covers upper-right quadrant (world x=+4, y=+4 -> screen x in [8..16), y in [0..8)).
        let tiled = world.spawn();
        world.add_component(
            tiled,
            crate::engine::sprite_renderer_from_handle(bordered_sprite)
                .with_draw_mode(SpriteDrawMode::Tiled)
                .with_size(Vector2::splat(8.0))
                .expect("size")
                .with_color(acacia_core::Color::new(1.0, 1.0, 0.0, 1.0))
                .with_sort_order(SortOrder::new(1))
                .with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask),
        );
        world.add_component(
            tiled,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(4.0, 4.0))
                .to_world(),
        );

        // Polygon sprite (order 2) covers lower-left quadrant (world x=-4, y=-4 -> screen x in [0..8), y in [8..16)).
        let poly = world.spawn();
        world.add_component(
            poly,
            crate::engine::sprite_renderer_from_handle(poly_blue)
                .with_sort_order(SortOrder::new(2))
                .with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask),
        );
        world.add_component(
            poly,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(-4.0, -4.0))
                .with_local_scale(Vector2::splat(0.5))
                .to_world(),
        );

        let pixels = filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, true);
        // (2, 2): inside triangle mask -> sliced green visible.
        assert_eq!(
            pixel_at(&pixels, 16, 2, 2),
            [0, 255, 0, 255],
            "sliced visible inside poly mask"
        );
        // (10, 2): inside triangle mask (x+y=12 < 16) -> tiled sprite covers this spot (green*yellow = green).
        assert_eq!(
            pixel_at(&pixels, 16, 10, 2),
            [0, 255, 0, 255],
            "tiled visible inside poly mask"
        );
        // (2, 10): inside triangle mask (x+y=12 < 16) -> polygon blue sprite visible.
        assert_eq!(
            pixel_at(&pixels, 16, 2, 10),
            [0, 0, 255, 255],
            "polygon sprite visible inside poly mask"
        );
        // (13, 13): outside triangle mask -> all three masked out!
        assert_eq!(
            pixel_at(&pixels, 16, 13, 13),
            [0, 0, 0, 255],
            "masked out outside poly mask"
        );
    }

    // 2. RenderDrawContributor2D with VisibleInsideMask obeys SpriteMask stencil.
    {
        let mut textures = TextureStore::new();
        let mut world = mask_world();
        let mask_sprite = solid_sprite(&gpu, &mut textures, [255, 255, 255, 255], 8);
        let mask = world.spawn();
        world.add_component(mask, crate::engine::sprite_mask_from_handle(mask_sprite));
        world.add_component(mask, acacia_ecs::Transform2D::identity().to_world());

        let mut registry = RenderDrawRegistry2D::default();
        registry.register(RenderDrawContributor2D::new(
            "test.fullscreen_stencil",
            collect_fullscreen_stencil_draw,
            submit_fullscreen_stencil_draw,
        ));
        world.insert_resource(registry);

        let pixels = filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, true);
        assert_eq!(
            pixel_at(&pixels, 16, 2, 8),
            [0, 0, 0, 255],
            "contributor masked out outside"
        );
        assert_eq!(
            pixel_at(&pixels, 16, 8, 8),
            [255, 0, 255, 255],
            "contributor visible inside"
        );
    }
}
