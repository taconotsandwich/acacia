//! 2D light `target_sort_layers` real-GPU pixel tests: unblended normal-alpha
//! layer writes over lower layers, all four 2D light types (including high
//! bitset layers >= 128), zero-alpha margin discard, `SortingGroup` effective
//! sort layers, `Tilemap2D`, masked sprites, `SkeletonRenderer`, and bit-for-bit
//! parity when target layers are empty.

use acacia_core::engine::ToScript;
use std::f32::consts::FRAC_PI_2;

use acacia_app::{App, DefaultPlugins, FrameExecution, SortLayer, SortOrder};
use acacia_core::{AssetId, Color, Rect, RectInt, Vector2, Vector2Int};
use acacia_ecs::{Children, Parent, Transform2D};
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, GpuTextureId, TextureStore};
use acacia_light2d::{AmbientLight, DirectionalLight2D, LightPlugin2D, PointLight2D, SpotLight2D};
use acacia_loader::Handle;
use acacia_node::NodePlugin;
use acacia_render::{AcaciaRenderer, CameraClearMode};
use acacia_render2d::{
    RenderPlugin2D, SortingGroup, SpriteMask, SpriteMaskInteraction, SpritePlugin, SpriteRenderer, TextureAtlas,
};
use acacia_rhi::TextureFormat;
use acacia_shader_groups::CrateRegistry;
use acacia_tilemap::{TileCell2D, TileData2D, TileDef2D, Tilemap2D, TilemapRenderPlugin2D};
use glam::{UVec2, Vec2};

use acacia_shader_test_support::{SIZE, loaded, texture};

use super::super::render2d_frame::{RENDER2D_REGISTRIES, atlas, render2d_resources};
use super::{camera, camera_app_from, spawn_camera};

const GREY: u8 = 128;

fn build_lit_app(gpu: &GpuDevice, extra_registries: &[CrateRegistry], format: TextureFormat) -> (App, GpuTextureId) {
    let mut registries: Vec<CrateRegistry> = RENDER2D_REGISTRIES
        .iter()
        .copied()
        .chain([
            ("acacia-light2d", acacia_light2d::shader_registry::VARIANT_SETS),
            ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ])
        .collect();
    registries.extend_from_slice(extra_registries);
    let mut app = render2d_resources(gpu, &registries, AcaciaRenderer::new());
    app.add_plugins(DefaultPlugins);
    app.add_resource(BufferStore::new());
    app.add_resource(BindGroupStore::new());
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin2D);
    app.add_plugin(SpritePlugin);
    app.add_plugin(RenderPlugin2D);
    app.add_plugin(TilemapRenderPlugin2D);
    let (mut app, output) = camera_app_from(gpu, app, format);
    spawn_camera(
        &mut app,
        camera(
            0,
            [0.0, 0.0, 1.0, 1.0],
            CameraClearMode::SolidColor,
            [0.0, 0.0, 0.0, 1.0],
        ),
        Vec2::ZERO,
    );
    (app, output)
}

fn step_and_read(app: &mut App, gpu: &GpuDevice, output: GpuTextureId) -> Vec<u8> {
    app.run_frame(FrameExecution::UpdateAndRender);
    app.world
        .resource::<acacia_render::FrameTarget>()
        .render_result()
        .expect("sort layer test frame must render");
    let textures = app.world.resource::<TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ))
}

fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let start = ((y * SIZE + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

fn atlas_from_rgba_with_mode(
    app: &mut App,
    gpu: &GpuDevice,
    rgba: &[u8],
    alpha_mode: acacia_render2d::SpriteAlphaEncoding,
) -> Handle<TextureAtlas> {
    let mut textures = app.world.resource_mut::<TextureStore>();
    let tex = texture(gpu, &mut textures, TextureFormat::Rgba8UnormSrgb);
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: textures.texture(tex).unwrap(),
            mip_level: 0,
            origin: acacia_rhi::Origin3d::default(),
            aspect: acacia_rhi::TextureAspect::All,
        },
        rgba,
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(SIZE * 4),
            rows_per_image: Some(SIZE),
        },
        acacia_rhi::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    loaded(acacia_render2d::engine::texture_atlas_from_data(
        acacia_render2d::engine::TextureAtlasData {
            gpu_texture: Some(tex),
            width: SIZE,
            height: SIZE,
            alpha_mode,
            ..Default::default()
        },
    ))
}

fn atlas_from_rgba(app: &mut App, gpu: &GpuDevice, rgba: &[u8]) -> Handle<TextureAtlas> {
    atlas_from_rgba_with_mode(app, gpu, rgba, acacia_render2d::SpriteAlphaEncoding::default())
}

fn spawn_rect_sprite(
    app: &mut App,
    atlas_handle: Handle<TextureAtlas>,
    size: Vec2,
    position: Vec2,
    sort_layer: SortLayer,
    tint: Color,
) -> acacia_core::Entity {
    let sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
        atlas_handle,
        Rect::from_min_max(Vector2::ZERO, size.to_script()),
        Vec2::splat(0.5),
        1.0,
    ));
    let tf = Transform2D::identity().with_local_position(position.to_script());
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        acacia_render2d::engine::sprite_renderer_from_handle(sprite)
            .with_sort_layer(sort_layer)
            .with_color(tint),
    );
    app.world.add_component(entity, tf);
    app.world.add_component(entity, tf.to_world());
    entity
}

fn spawn_half_tilemap(app: &mut App, gpu: &GpuDevice, origin: Vec2, sort_layer: SortLayer) -> acacia_core::Entity {
    let atlas_handle = atlas(app, gpu, [GREY, GREY, GREY, 255]);
    let tileset = loaded(acacia_tilemap::engine::tilemap2d::new_tileset_2d(
        atlas_handle,
        UVec2::new(32, SIZE),
        vec![TileDef2D::from_rect(Rect::from_min_max(
            Vector2::ZERO,
            Vector2::new(32.0, SIZE as f32),
        ))],
    ));
    let mut tilemap = Tilemap2D::empty(
        tileset,
        Handle::<TileData2D>::new(AssetId::new()),
        RectInt::default(),
        sort_layer,
        SortOrder::new(0),
    );
    tilemap.set_tile(Vector2Int::new(0, 0), TileCell2D::new(0)).unwrap();
    app.world.register_component::<Tilemap2D>("Tilemap2D");
    let tf = Transform2D::identity().with_local_position(origin.to_script());
    let entity = app.world.spawn();
    app.world.add_component(entity, tilemap);
    app.world.add_component(entity, tf);
    app.world.add_component(entity, tf.to_world());
    entity
}

/// The sort-layer value in `sprite_normal.a` is never blended: a
/// half-transparent sprite of layer 3 drawn over an opaque sprite of layer 1
/// must carry exact layer 3 (never blended toward layer 2), so a light
/// targeting only layer 1 (or layer 2) does not light the overlap pixel, while
/// a light targeting only layer 3 does.
#[test]
fn half_transparent_sprite_layer_is_never_blended_over_lower_layer() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    let render_with_target = |target_layer: u8, color: Color| {
        let (mut app, output) = build_lit_app(&gpu, &[], TextureFormat::Rgba8UnormSrgb);
        let opaque_atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
        let half_atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 128]);
        spawn_rect_sprite(
            &mut app,
            opaque_atlas,
            Vec2::splat(SIZE as f32),
            Vec2::ZERO,
            SortLayer::new(1),
            Color::WHITE,
        );
        // Half-transparent sprite on layer 3 covering the right half (x in [0, 32], pixels 32..64).
        spawn_rect_sprite(
            &mut app,
            half_atlas,
            Vec2::new(32.0, SIZE as f32),
            Vec2::new(16.0, 0.0),
            SortLayer::new(3),
            Color::WHITE,
        );
        let light = app.world.spawn();
        app.world.add_component(
            light,
            AmbientLight::default()
                .with_color(color)
                .unwrap()
                .with_target_sort_layers(vec![SortLayer::new(target_layer)]),
        );
        step_and_read(&mut app, &gpu, output)
    };

    // Light targeting only layer 1: left half lit, half-transparent layer-3 overlap dark.
    let layer1_px = render_with_target(1, Color::new(1.0, 0.0, 0.0, 1.0));
    assert!(
        pixel(&layer1_px, 16, 32)[0] > 80 && pixel(&layer1_px, 16, 32)[1] == 0,
        "layer-1 pixel outside overlap must be lit red: got {:?}",
        pixel(&layer1_px, 16, 32)
    );
    assert_eq!(
        pixel(&layer1_px, 48, 32),
        [0, 0, 0, 255],
        "half-transparent layer-3 pixel over layer 1 must NOT be lit by layer-1 light"
    );

    // Light targeting only layer 3: left half dark, half-transparent overlap lit green.
    let layer3_px = render_with_target(3, Color::new(0.0, 1.0, 0.0, 1.0));
    assert_eq!(
        pixel(&layer3_px, 16, 32),
        [0, 0, 0, 255],
        "layer-1 pixel outside overlap must stay dark under layer-3 light"
    );
    assert!(
        pixel(&layer3_px, 48, 32)[1] > 80 && pixel(&layer3_px, 48, 32)[0] == 0,
        "half-transparent layer-3 pixel must carry exact layer 3 and be lit green: got {:?}",
        pixel(&layer3_px, 48, 32)
    );

    // Light targeting only layer 2 (the 50/50 blended average of 1 and 3): both halves dark.
    let layer2_px = render_with_target(2, Color::new(0.0, 0.0, 1.0, 1.0));
    assert_eq!(
        pixel(&layer2_px, 16, 32),
        [0, 0, 0, 255],
        "layer-1 pixel must stay dark under layer-2 light"
    );
    assert_eq!(
        pixel(&layer2_px, 48, 32),
        [0, 0, 0, 255],
        "half-transparent layer-3 over layer 1 must never blend to layer 2"
    );
}

#[test]
fn all_four_2d_light_types_respect_target_sort_layers_and_empty_lights_all() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    let render_case = |add_light: &dyn Fn(&mut App, Vec<SortLayer>), targets: Vec<SortLayer>| {
        let (mut app, output) = build_lit_app(&gpu, &[], TextureFormat::Rgba8UnormSrgb);
        let grey_atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
        // Left half on layer 1 (low bitset), right half on layer 200 (high bitset >= 128).
        spawn_rect_sprite(
            &mut app,
            grey_atlas.clone(),
            Vec2::new(32.0, SIZE as f32),
            Vec2::new(-16.0, 0.0),
            SortLayer::new(1),
            Color::WHITE,
        );
        spawn_rect_sprite(
            &mut app,
            grey_atlas,
            Vec2::new(32.0, SIZE as f32),
            Vec2::new(16.0, 0.0),
            SortLayer::new(200),
            Color::WHITE,
        );
        add_light(&mut app, targets);
        step_and_read(&mut app, &gpu, output)
    };

    type LightSpawner = (&'static str, fn(&mut App, Vec<SortLayer>));
    let cases: [LightSpawner; 4] = [
        ("AmbientLight", |app, targets| {
            let e = app.world.spawn();
            app.world
                .add_component(e, AmbientLight::default().with_target_sort_layers(targets));
        }),
        ("DirectionalLight2D", |app, targets| {
            let e = app.world.spawn();
            let tf = Transform2D::identity();
            app.world.add_component(e, tf);
            app.world.add_component(e, tf.to_world());
            app.world.add_component(
                e,
                DirectionalLight2D::default()
                    .with_direction(Vector2::UNIT_X)
                    .unwrap()
                    .with_target_sort_layers(targets),
            );
        }),
        ("PointLight2D", |app, targets| {
            let e = app.world.spawn();
            let tf = Transform2D::identity();
            app.world.add_component(e, tf);
            app.world.add_component(e, tf.to_world());
            app.world.add_component(
                e,
                PointLight2D::default()
                    .with_radius(128.0)
                    .and_then(|l| l.with_intensity(10.0))
                    .unwrap()
                    .with_target_sort_layers(targets),
            );
        }),
        ("SpotLight2D", |app, targets| {
            let e = app.world.spawn();
            let tf = Transform2D::identity()
                .with_local_position(Vector2::new(0.0, -28.0))
                .with_local_rotation(FRAC_PI_2);
            app.world.add_component(e, tf);
            app.world.add_component(e, tf.to_world());
            app.world.add_component(
                e,
                SpotLight2D::default()
                    .with_radius(128.0)
                    .and_then(|l| l.with_intensity(15.0))
                    .and_then(|l| l.with_outer_angle(1.3))
                    .and_then(|l| l.with_inner_angle(0.9))
                    .unwrap()
                    .with_target_sort_layers(targets),
            );
        }),
    ];

    for (name, add_light) in cases {
        let only_1 = render_case(&add_light, vec![SortLayer::new(1)]);
        assert!(
            pixel(&only_1, 16, 32)[0] > 40,
            "{name} targeting layer 1 must light left sprite: got {:?}",
            pixel(&only_1, 16, 32)
        );
        assert_eq!(
            pixel(&only_1, 48, 32),
            [0, 0, 0, 255],
            "{name} targeting layer 1 must leave layer 200 sprite dark"
        );

        let only_200 = render_case(&add_light, vec![SortLayer::new(200)]);
        assert_eq!(
            pixel(&only_200, 16, 32),
            [0, 0, 0, 255],
            "{name} targeting layer 200 must leave layer 1 sprite dark"
        );
        assert!(
            pixel(&only_200, 48, 32)[0] > 40,
            "{name} targeting layer 200 must light right sprite: got {:?}",
            pixel(&only_200, 48, 32)
        );

        let all = render_case(&add_light, Vec::new());
        assert!(
            pixel(&all, 16, 32)[0] > 40 && pixel(&all, 48, 32)[0] > 40,
            "{name} with empty target_sort_layers must light both layers: left={:?}, right={:?}",
            pixel(&all, 16, 32),
            pixel(&all, 48, 32)
        );
    }
}

#[test]
fn zero_alpha_sprite_margin_does_not_clobber_background_sort_layer() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut split_rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for _y in 0..SIZE {
        for x in 0..SIZE {
            if x < SIZE / 2 {
                split_rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                split_rgba.extend_from_slice(&[GREY, GREY, GREY, 255]);
            }
        }
    }

    let render_with_target = |target_layer: u8| {
        let (mut app, output) = build_lit_app(&gpu, &[], TextureFormat::Rgba8UnormSrgb);
        let bg_atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
        let fg_atlas = atlas_from_rgba(&mut app, &gpu, &split_rgba);
        spawn_rect_sprite(
            &mut app,
            bg_atlas,
            Vec2::splat(SIZE as f32),
            Vec2::ZERO,
            SortLayer::new(1),
            Color::WHITE,
        );
        spawn_rect_sprite(
            &mut app,
            fg_atlas,
            Vec2::splat(SIZE as f32),
            Vec2::ZERO,
            SortLayer::new(4),
            Color::WHITE,
        );
        let light = app.world.spawn();
        app.world.add_component(
            light,
            AmbientLight::default().with_target_sort_layers(vec![SortLayer::new(target_layer)]),
        );
        step_and_read(&mut app, &gpu, output)
    };

    let lit_1 = render_with_target(1);
    assert!(
        pixel(&lit_1, 16, 32)[0] > 80,
        "transparent margin of layer-4 sprite must not clobber layer-1 pixel: got {:?}",
        pixel(&lit_1, 16, 32)
    );
    assert_eq!(
        pixel(&lit_1, 48, 32),
        [0, 0, 0, 255],
        "opaque half of layer-4 sprite must stay dark under layer-1 light"
    );

    let lit_4 = render_with_target(4);
    assert_eq!(
        pixel(&lit_4, 16, 32),
        [0, 0, 0, 255],
        "transparent margin of layer-4 sprite must not receive layer-4 light"
    );
    assert!(
        pixel(&lit_4, 48, 32)[0] > 80,
        "opaque half of layer-4 sprite must be lit by layer-4 light: got {:?}",
        pixel(&lit_4, 48, 32)
    );
}

#[test]
fn sorting_group_uses_effective_group_sort_layer_for_lighting() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    let render_with_target = |target_layer: u8| {
        let (mut app, output) = build_lit_app(&gpu, &[], TextureFormat::Rgba8UnormSrgb);
        let grey_atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
        let group = app.world.spawn();
        let group_tf = Transform2D::identity();
        app.world.add_component(group, group_tf);
        app.world.add_component(group, group_tf.to_world());
        app.world
            .add_component(group, SortingGroup::new().with_sort_layer(SortLayer::new(5)));

        // Child sprite declares own sort_layer = 1, overridden to effective layer 5 by SortingGroup.
        let child = spawn_rect_sprite(
            &mut app,
            grey_atlas,
            Vec2::splat(SIZE as f32),
            Vec2::ZERO,
            SortLayer::new(1),
            Color::WHITE,
        );
        app.world.add_component(child, Parent(group));
        app.world.add_component(group, Children(vec![child].into()));

        let light = app.world.spawn();
        app.world.add_component(
            light,
            AmbientLight::default().with_target_sort_layers(vec![SortLayer::new(target_layer)]),
        );
        step_and_read(&mut app, &gpu, output)
    };

    let lit_1 = render_with_target(1);
    assert_eq!(
        pixel(&lit_1, 32, 32),
        [0, 0, 0, 255],
        "child inside SortingGroup(5) must NOT be lit by light targeting child's own layer 1"
    );

    let lit_5 = render_with_target(5);
    assert!(
        pixel(&lit_5, 32, 32)[0] > 80,
        "child inside SortingGroup(5) must be lit by light targeting effective layer 5: got {:?}",
        pixel(&lit_5, 32, 32)
    );
}

#[test]
fn lit_tilemap_2d_respects_target_sort_layers() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    let render_with_target = |target_layer: u8| {
        let (mut app, output) = build_lit_app(&gpu, &[], TextureFormat::Rgba8UnormSrgb);
        spawn_half_tilemap(&mut app, &gpu, Vec2::new(-32.0, -32.0), SortLayer::new(2));
        spawn_half_tilemap(&mut app, &gpu, Vec2::new(0.0, -32.0), SortLayer::new(7));
        let light = app.world.spawn();
        app.world.add_component(
            light,
            AmbientLight::default().with_target_sort_layers(vec![SortLayer::new(target_layer)]),
        );
        step_and_read(&mut app, &gpu, output)
    };

    let lit_2 = render_with_target(2);
    assert!(
        pixel(&lit_2, 16, 32)[0] > 80,
        "layer-2 Tilemap2D must be lit by layer-2 light: got {:?}",
        pixel(&lit_2, 16, 32)
    );
    assert_eq!(
        pixel(&lit_2, 48, 32),
        [0, 0, 0, 255],
        "layer-7 Tilemap2D must stay dark under layer-2 light"
    );

    let lit_7 = render_with_target(7);
    assert_eq!(
        pixel(&lit_7, 16, 32),
        [0, 0, 0, 255],
        "layer-2 Tilemap2D must stay dark under layer-7 light"
    );
    assert!(
        pixel(&lit_7, 48, 32)[0] > 80,
        "layer-7 Tilemap2D must be lit by layer-7 light: got {:?}",
        pixel(&lit_7, 48, 32)
    );
}

#[test]
fn a_tilemap_in_a_sorting_group_draws_among_its_sprites_and_lights_on_its_layer() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, output) = build_lit_app(&gpu, &[], TextureFormat::Rgba8UnormSrgb);
    let full = Vec2::splat(SIZE as f32);
    let red = atlas(&mut app, &gpu, [GREY, 0, 0, 255]);
    let green = atlas(&mut app, &gpu, [0, GREY, 0, 255]);
    let blue = atlas(&mut app, &gpu, [0, 0, GREY, 255]);

    let group = app.world.spawn();
    let group_tf = Transform2D::identity();
    app.world.add_component(group, group_tf);
    app.world.add_component(group, group_tf.to_world());
    app.world
        .add_component(group, SortingGroup::new().with_sort_layer(SortLayer::new(5)));
    // Between the tilemap's own layer and the group's.
    spawn_rect_sprite(&mut app, blue, full, Vec2::ZERO, SortLayer::new(3), Color::WHITE);
    let children = vec![
        spawn_rect_sprite(&mut app, red, full, Vec2::ZERO, SortLayer::new(0), Color::WHITE),
        spawn_half_tilemap(&mut app, &gpu, Vec2::new(-32.0, -32.0), SortLayer::new(1)),
        spawn_rect_sprite(
            &mut app,
            green,
            Vec2::splat(16.0),
            Vec2::new(-16.0, 0.0),
            SortLayer::new(2),
            Color::WHITE,
        ),
    ];
    for &child in &children {
        app.world.add_component(child, Parent(group));
    }
    app.world.add_component(group, Children(children.into()));
    let light = app.world.spawn();
    app.world.add_component(
        light,
        AmbientLight::default().with_target_sort_layers(vec![SortLayer::new(5)]),
    );

    let px = step_and_read(&mut app, &gpu, output);
    let lit = pixel(&px, 4, 8)[0];
    assert!(
        lit > 80,
        "the group's light reaches the tilemap: {:?}",
        pixel(&px, 4, 8)
    );
    assert_eq!(
        pixel(&px, 4, 8),
        [lit, lit, lit, 255],
        "the tilemap covers the back sprite"
    );
    assert_eq!(
        pixel(&px, 16, 32),
        [0, lit, 0, 255],
        "the front sprite covers the tilemap"
    );
    assert_eq!(
        pixel(&px, 48, 32),
        [lit, 0, 0, 255],
        "the back sprite shows beside the tilemap"
    );
}

#[test]
fn masked_sprite_respects_target_sort_layers() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    let render_with_target = |target_layer: u8| {
        let (mut app, output) = build_lit_app(&gpu, &[], TextureFormat::Rgba8UnormSrgb);
        let grey_atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
        // Full background sprite on layer 1.
        spawn_rect_sprite(
            &mut app,
            grey_atlas.clone(),
            Vec2::splat(SIZE as f32),
            Vec2::ZERO,
            SortLayer::new(1),
            Color::WHITE,
        );
        // SpriteMask covering the right half (x in [0, 32]).
        let mask_sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
            grey_atlas.clone(),
            Rect::from_min_max(Vector2::ZERO, Vector2::new(32.0, SIZE as f32)),
            Vec2::splat(0.5),
            1.0,
        ));
        let mask_tf = Transform2D::identity().with_local_position(Vector2::new(16.0, 0.0));
        let mask = app.world.spawn();
        app.world
            .add_component(mask, acacia_render2d::engine::sprite_mask_from_handle(mask_sprite));
        app.world.add_component(mask, mask_tf);
        app.world.add_component(mask, mask_tf.to_world());

        // Full-view masked sprite on layer 6 visible only inside the right-half mask.
        let masked_sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
            grey_atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(SIZE as f32)),
            Vec2::splat(0.5),
            1.0,
        ));
        let masked = app.world.spawn();
        let masked_tf = Transform2D::identity();
        app.world.add_component(
            masked,
            acacia_render2d::engine::sprite_renderer_from_handle(masked_sprite)
                .with_sort_layer(SortLayer::new(6))
                .with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask),
        );
        app.world.add_component(masked, masked_tf);
        app.world.add_component(masked, masked_tf.to_world());

        let light = app.world.spawn();
        app.world.add_component(
            light,
            AmbientLight::default().with_target_sort_layers(vec![SortLayer::new(target_layer)]),
        );
        step_and_read(&mut app, &gpu, output)
    };

    let lit_1 = render_with_target(1);
    assert!(
        pixel(&lit_1, 16, 32)[0] > 80,
        "unmasked layer-1 background must be lit by layer-1 light: got {:?}",
        pixel(&lit_1, 16, 32)
    );
    assert_eq!(
        pixel(&lit_1, 48, 32),
        [0, 0, 0, 255],
        "masked layer-6 sprite must NOT be lit by layer-1 light"
    );

    let lit_6 = render_with_target(6);
    assert_eq!(
        pixel(&lit_6, 16, 32),
        [0, 0, 0, 255],
        "outside mask must stay on layer 1 and stay dark under layer-6 light"
    );
    assert!(
        pixel(&lit_6, 48, 32)[0] > 80,
        "masked layer-6 sprite inside mask must be lit by layer-6 light: got {:?}",
        pixel(&lit_6, 48, 32)
    );
}

#[test]
fn empty_target_sort_layers_matches_unfiltered_lighting_bit_for_bit() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    for format in [TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgba8Unorm] {
        let render_scene = |add_unused_layer_light: bool| {
            let (mut app, output) = build_lit_app(&gpu, &[], format);
            let grey_atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
            spawn_rect_sprite(
                &mut app,
                grey_atlas.clone(),
                Vec2::new(32.0, SIZE as f32),
                Vec2::new(-16.0, 0.0),
                SortLayer::new(0),
                Color::WHITE,
            );
            spawn_rect_sprite(
                &mut app,
                grey_atlas,
                Vec2::new(32.0, SIZE as f32),
                Vec2::new(16.0, 0.0),
                SortLayer::new(5),
                Color::WHITE,
            );
            let amb = app.world.spawn();
            app.world
                .add_component(amb, AmbientLight::default().with_intensity(0.25).unwrap());
            let dir = app.world.spawn();
            let dir_tf = Transform2D::identity();
            app.world.add_component(dir, dir_tf);
            app.world.add_component(dir, dir_tf.to_world());
            app.world.add_component(
                dir,
                DirectionalLight2D::default()
                    .with_direction(Vector2::UNIT_X)
                    .and_then(|l| l.with_intensity(0.4))
                    .unwrap(),
            );
            let pt = app.world.spawn();
            let pt_tf = Transform2D::identity();
            app.world.add_component(pt, pt_tf);
            app.world.add_component(pt, pt_tf.to_world());
            app.world.add_component(
                pt,
                PointLight2D::default()
                    .with_radius(48.0)
                    .and_then(|l| l.with_intensity(2.0))
                    .unwrap(),
            );
            if add_unused_layer_light {
                let extra = app.world.spawn();
                app.world.add_component(
                    extra,
                    AmbientLight::default()
                        .with_color(Color::new(1.0, 0.0, 0.0, 1.0))
                        .and_then(|l| l.with_intensity(5.0))
                        .unwrap()
                        .with_target_sort_layers(vec![SortLayer::new(99)]),
                );
            }
            step_and_read(&mut app, &gpu, output)
        };

        let baseline = render_scene(false);
        let with_unused_layer = render_scene(true);
        assert_eq!(
            baseline, with_unused_layer,
            "{format:?}: scene with default empty target_sort_layers must stay bit-for-bit identical"
        );
    }
}

#[cfg(feature = "acacia-animation2d")]
#[test]
fn lit_skeleton_2d_respects_target_sort_layers() {
    use acacia_animation2d::skeleton::{
        Attachment2D, BoneData2D, BoneInheritMode, BonePose2D, RegionAttachment2D, ResolvedAttachment2D,
        SKELETON2D_FORMAT_VERSION, SkeletonPose2D, SlotBlendMode, SlotData2D, StoredSkeleton2D, StoredSkin2D,
        StoredSkinEntry2D,
    };
    use acacia_animation2d::{AnimationPlugin2D, SkeletonRenderPlugin2D, SkeletonRenderer};
    use uuid::Uuid;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    let render_with_target = |target_layer: u8| {
        let extra: &[CrateRegistry] = &[(
            "acacia-animation2d",
            acacia_animation2d::shaders::SKELETON2D_SHADER_VARIANTS,
        )];
        let (mut app, output) = build_lit_app(&gpu, extra, TextureFormat::Rgba8UnormSrgb);
        app.add_plugin(AnimationPlugin2D);
        app.add_plugin(SkeletonRenderPlugin2D);
        acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();

        let grey_atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
        let sp = acacia_render2d::engine::sprite_from_atlas(
            grey_atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(SIZE as f32)),
            Vec2::splat(0.5),
            1.0,
        );
        let sprite_id = AssetId::from_uuid(Uuid::from_u128(0x9901));
        let stored = StoredSkeleton2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "lit_layer_skel".into(),
            bones: vec![BoneData2D {
                name: "root".into(),
                parent: None,
                length: 0.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            }],
            slots: vec![SlotData2D {
                name: "body".into(),
                bone: 0,
                attachment: Some("quad".into()),
                color: Color::WHITE,
                dark_color: None,
                blend_mode: SlotBlendMode::Normal,
            }],
            default_skin: StoredSkin2D {
                version: SKELETON2D_FORMAT_VERSION,
                name: "default".into(),
                skeleton: AssetId::NIL,
                bones: Vec::new(),
                ik_constraints: Vec::new(),
                transform_constraints: Vec::new(),
                path_constraints: Vec::new(),
                physics_constraints: Vec::new(),
                entries: vec![StoredSkinEntry2D {
                    slot: 0,
                    name: "quad".into(),
                    attachment: Attachment2D::Region(RegionAttachment2D {
                        sprite: sprite_id,
                        offset: Vector2::ZERO,
                        rotation: 0.0,
                        scale: Vector2::ONE,
                        size: Vector2::splat(32.0),
                        color: Color::WHITE,
                        sequence_frames: Vec::new(),
                    }),
                }],
            },
            ik_constraints: Vec::new(),
            transform_constraints: Vec::new(),
            path_constraints: Vec::new(),
            physics_constraints: Vec::new(),
            named_skins: Vec::new(),
            named_clips: Vec::new(),
        };
        let skel = acacia_animation2d::engine::skeleton_from_stored(stored).unwrap();
        for entry in acacia_animation2d::engine::skin_entries(acacia_animation2d::engine::skeleton_default_skin(&skel))
        {
            if let ResolvedAttachment2D::Region { sprite, .. } = &entry.attachment {
                let _ = acacia_loader::engine::handle_set_loading(sprite);
                let _ = acacia_loader::engine::handle_set_loaded(sprite, sp.clone());
            }
        }
        let skel_handle = loaded(skel);
        let mut anim = acacia_animation2d::engine::animator_2d_new(skel_handle.clone());
        *acacia_animation2d::engine::animator_2d_pose_mut(&mut anim) = SkeletonPose2D::new(&skel_handle.get().unwrap());

        let skel_entity = app.world.spawn();
        let tf = Transform2D::identity();
        app.world.add_component(skel_entity, anim);
        app.world.add_component(
            skel_entity,
            SkeletonRenderer::default().with_sort_layer(SortLayer::new(3)),
        );
        app.world.add_component(skel_entity, tf);
        app.world.add_component(skel_entity, tf.to_world());

        let light = app.world.spawn();
        app.world.add_component(
            light,
            AmbientLight::default().with_target_sort_layers(vec![SortLayer::new(target_layer)]),
        );
        step_and_read(&mut app, &gpu, output)
    };

    let lit_1 = render_with_target(1);
    assert_eq!(
        pixel(&lit_1, 32, 32),
        [0, 0, 0, 255],
        "layer-3 SkeletonRenderer must stay dark under layer-1 light"
    );

    let lit_3 = render_with_target(3);
    assert!(
        pixel(&lit_3, 32, 32)[0] > 80,
        "layer-3 SkeletonRenderer must be lit by layer-3 light: got {:?}",
        pixel(&lit_3, 32, 32)
    );
}

mod special;
