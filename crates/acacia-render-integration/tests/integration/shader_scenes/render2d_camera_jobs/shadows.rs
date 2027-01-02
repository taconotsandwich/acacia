//! Per-light 2D shadow controls: `casts_shadows`, `shadow_strength`, and
//! `shadow_softness` rendered through the 2D shadow and lighting passes.

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_binary::{Table, Value};
use acacia_core::engine::ToScript;
use acacia_core::{Entity, Rect, Vector2, Vector2Int};
use acacia_ecs::Transform2D;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, GpuTextureId};
use acacia_light2d::frame_prep::SHADOW_LIGHT_SOFT_CAP;
use acacia_light2d::{LightPlugin2D, PointLight2D, ShadowCaster};
use acacia_node::{NodeComponentRegistry, NodePlugin};
use acacia_render::{AcaciaRenderer, CameraClearMode};
use acacia_render2d::{RenderPlugin2D, SpritePlugin};
use acacia_rhi::TextureFormat;
use acacia_shader_groups::CrateRegistry;
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use glam::Vec2;

use acacia_shader_test_support::{SIZE, loaded};

use super::super::render2d_frame::{RENDER2D_REGISTRIES, atlas, render2d_resources};
use super::{camera, camera_app_from, spawn_camera};

const GREY: u8 = 128;

fn build_shadow_scene(
    gpu: &GpuDevice,
    caster_shape: Vec<Vec2>,
    lights: &[(Vec2, PointLight2D)],
) -> (App, GpuTextureId, Vec<Entity>) {
    let registries: Vec<CrateRegistry> = RENDER2D_REGISTRIES
        .iter()
        .copied()
        .chain([
            ("acacia-light2d", acacia_light2d::shader_registry::VARIANT_SETS),
            ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ])
        .collect();
    let mut app = render2d_resources(gpu, &registries, AcaciaRenderer::new());
    app.add_plugins(DefaultPlugins);
    app.add_resource(BufferStore::new());
    app.add_resource(BindGroupStore::new());
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin2D);
    app.add_plugin(SpritePlugin);
    app.add_plugin(RenderPlugin2D);
    let (mut app, output) = camera_app_from(gpu, app, TextureFormat::Rgba8UnormSrgb);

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

    let bg_atlas = atlas(&mut app, gpu, [GREY, GREY, GREY, 255]);
    let bg_sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
        bg_atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(SIZE as f32)),
        Vec2::splat(0.5),
        1.0,
    ));
    let bg = app.world.spawn();
    app.world
        .add_component(bg, acacia_render2d::engine::sprite_renderer_from_handle(bg_sprite));
    app.world.add_component(bg, WorldTransform2D::default());

    let caster = app.world.spawn();
    let caster_tf = Transform2D::identity();
    app.world.add_component(caster, caster_tf);
    app.world.add_component(caster, caster_tf.to_world());
    app.world.add_component(
        caster,
        ShadowCaster::default().with_shape(caster_shape.to_script()).unwrap(),
    );

    let mut light_entities = Vec::with_capacity(lights.len());
    for (pos, light) in lights {
        let entity = app.world.spawn();
        let tf = Transform2D::identity().with_local_position(pos.to_script());
        app.world.add_component(entity, tf);
        app.world.add_component(entity, tf.to_world());
        app.world.add_component(entity, light.clone());
        light_entities.push(entity);
    }

    (app, output, light_entities)
}

fn step_and_read(app: &mut App, gpu: &GpuDevice, output: GpuTextureId) -> Vec<u8> {
    app.run_frame(FrameExecution::UpdateAndRender);
    app.world
        .resource::<acacia_render::FrameTarget>()
        .render_result()
        .expect("2D shadow test frame must render");
    let textures = app.world.resource::<acacia_gpu::TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ))
}

fn render_shadow_scene(gpu: &GpuDevice, caster_shape: Vec<Vec2>, lights: &[(Vec2, PointLight2D)]) -> Vec<u8> {
    let (mut app, output, _) = build_shadow_scene(gpu, caster_shape, lights);
    step_and_read(&mut app, gpu, output)
}

fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let start = ((y * SIZE + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

fn vertical_wall() -> Vec<Vec2> {
    vec![
        Vec2::new(-2.0, -16.0),
        Vec2::new(2.0, -16.0),
        Vec2::new(2.0, 16.0),
        Vec2::new(-2.0, 16.0),
    ]
}

fn srgb_to_linear(value: u8) -> f32 {
    let c = value as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[test]
fn point_light_casts_shadows_false_unshadows_and_frees_shadow_slot() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let pos = Vec2::new(-6.0, 0.0);
    let base = PointLight2D::default()
        .with_range(64.0)
        .and_then(|l| l.with_intensity(20.0))
        .unwrap();

    let no_caster = render_shadow_scene(&gpu, Vec::new(), &[(pos, base.clone())]);
    let expected_lit_right = pixel(&no_caster, 44, 32)[0];
    assert!(
        expected_lit_right > 60,
        "unoccluded right probe must be clearly lit: {expected_lit_right}"
    );

    let shadowed = render_shadow_scene(&gpu, vertical_wall(), &[(pos, base.clone())]);
    assert!(
        pixel(&shadowed, 20, 32)[0] > 60 && pixel(&shadowed, 44, 32)[0] <= 1,
        "casting light must light left and shadow right: left={:?}, right={:?}",
        pixel(&shadowed, 20, 32),
        pixel(&shadowed, 44, 32)
    );

    let unshadowed = render_shadow_scene(&gpu, vertical_wall(), &[(pos, base.clone().with_casts_shadows(false))]);
    assert!(
        pixel(&unshadowed, 44, 32)[0].abs_diff(expected_lit_right) <= 1,
        "casts_shadows=false must match the unoccluded right probe: got {:?}, want {expected_lit_right}",
        pixel(&unshadowed, 44, 32)
    );

    let mut lights = Vec::with_capacity(SHADOW_LIGHT_SOFT_CAP + 1);
    let filler = PointLight2D::default()
        .with_range(64.0)
        .and_then(|l| l.with_intensity(0.0))
        .unwrap()
        .with_casts_shadows(false);
    for _ in 0..SHADOW_LIGHT_SOFT_CAP {
        lights.push((pos, filler.clone()));
    }
    lights.push((pos, base));
    let budgeted = render_shadow_scene(&gpu, vertical_wall(), &lights);
    assert!(
        pixel(&budgeted, 20, 32)[0] > 60 && pixel(&budgeted, 44, 32)[0] <= 1,
        "16 non-casting lights must not starve the 17th casting light: left={:?}, right={:?}",
        pixel(&budgeted, 20, 32),
        pixel(&budgeted, 44, 32)
    );
}

#[test]
fn point_light_shadow_strength_scales_shadow_occlusion() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let pos = Vec2::new(-6.0, 0.0);
    let make = |strength: f32| {
        PointLight2D::default()
            .with_range(64.0)
            .and_then(|l| l.with_intensity(20.0))
            .and_then(|l| l.with_shadow_strength(strength))
            .unwrap()
    };

    let unshadowed = render_shadow_scene(&gpu, Vec::new(), &[(pos, make(1.0))]);
    let zero = render_shadow_scene(&gpu, vertical_wall(), &[(pos, make(0.0))]);
    let half = render_shadow_scene(&gpu, vertical_wall(), &[(pos, make(0.5))]);
    let full = render_shadow_scene(&gpu, vertical_wall(), &[(pos, make(1.0))]);

    let lit_ref = pixel(&unshadowed, 20, 32)[0];
    assert_eq!(pixel(&zero, 20, 32)[0], lit_ref);
    assert_eq!(pixel(&half, 20, 32)[0], lit_ref);
    assert_eq!(pixel(&full, 20, 32)[0], lit_ref);

    let r_unshadowed = pixel(&unshadowed, 44, 32)[0];
    let r_zero = pixel(&zero, 44, 32)[0];
    let r_half = pixel(&half, 44, 32)[0];
    let r_full = pixel(&full, 44, 32)[0];

    assert!(
        r_unshadowed > 60 && r_unshadowed < 245,
        "unshadowed right probe must be cleanly mid-range: {r_unshadowed}"
    );
    assert!(
        r_zero.abs_diff(r_unshadowed) <= 1,
        "shadow_strength=0.0 must match unshadowed: got {r_zero}, want {r_unshadowed}"
    );
    assert!(r_full <= 1, "shadow_strength=1.0 must fully occlude: got {r_full}");

    let ratio = srgb_to_linear(r_half) / srgb_to_linear(r_unshadowed);
    assert!(
        (ratio - 0.5).abs() < 0.05,
        "shadow_strength=0.5 must transmit half the linear light behind the caster: \
         r_half={r_half}, r_unshadowed={r_unshadowed}, linear ratio={ratio:.4}"
    );
}

#[test]
fn point_light_shadow_softness_feathers_shadow_edge() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let pos = Vec2::new(-10.0, 0.0);
    // Top corner sits on y = 0 so the shadow boundary runs horizontally along
    // the 0 / 2pi angle seam and probes both penumbra feathering and wrap.
    let half_wall = vec![
        Vec2::new(-1.0, -20.0),
        Vec2::new(1.0, -20.0),
        Vec2::new(1.0, 0.0),
        Vec2::new(-1.0, 0.0),
    ];
    let make = |softness: f32| {
        PointLight2D::default()
            .with_range(64.0)
            .and_then(|l| l.with_intensity(25.0))
            .and_then(|l| l.with_shadow_softness(softness))
            .unwrap()
    };

    let unshadowed = render_shadow_scene(&gpu, Vec::new(), &[(pos, make(0.0))]);
    let hard = render_shadow_scene(&gpu, half_wall.clone(), &[(pos, make(0.0))]);
    let medium = render_shadow_scene(&gpu, half_wall.clone(), &[(pos, make(0.5))]);
    let soft = render_shadow_scene(&gpu, half_wall, &[(pos, make(1.0))]);

    let col = 52;
    let lit_far_hard = pixel(&hard, col, 16)[0];
    let lit_far_soft = pixel(&soft, col, 16)[0];
    assert!(
        lit_far_hard > 60 && lit_far_hard < 245 && lit_far_soft.abs_diff(lit_far_hard) <= 1,
        "far lit pixel must stay mid-range and unchanged: hard={lit_far_hard}, soft={lit_far_soft}"
    );
    assert!(
        pixel(&hard, col, 48)[0] <= 1 && pixel(&soft, col, 48)[0] <= 1,
        "deep umbra pixel must stay dark: hard={}, soft={}",
        pixel(&hard, col, 48)[0],
        pixel(&soft, col, 48)[0]
    );

    let vis_column = |pixels: &[u8]| -> Vec<f32> {
        (16..=48)
            .map(|y| srgb_to_linear(pixel(pixels, col, y)[0]) / srgb_to_linear(pixel(&unshadowed, col, y)[0]))
            .collect()
    };
    let hard_vis = vis_column(&hard);
    let med_vis = vis_column(&medium);
    let soft_vis = vis_column(&soft);

    let intermediate = |vals: &[f32]| vals.iter().filter(|&&v| v > 0.1 && v < 0.9).count();
    let hard_mid = intermediate(&hard_vis);
    let med_mid = intermediate(&med_vis);
    let soft_mid = intermediate(&soft_vis);

    assert_eq!(
        hard_mid, 0,
        "shadow_softness=0.0 must keep a hard edge with no penumbra pixels: {hard_vis:?}"
    );
    assert!(
        soft_mid >= 4,
        "shadow_softness=1.0 must produce a multi-pixel penumbra: soft_mid={soft_mid}, {soft_vis:?}"
    );
    assert!(
        med_mid >= 1 && med_mid < soft_mid,
        "shadow_softness=0.5 must produce a narrower penumbra than 1.0: med_mid={med_mid}, soft_mid={soft_mid}, \
         med={med_vis:?}, soft={soft_vis:?}"
    );

    for pair in soft_vis.windows(2) {
        assert!(
            pair[0] + 0.02 >= pair[1],
            "soft shadow visibility must decrease monotonically from lit into umbra: {soft_vis:?}"
        );
    }
}

#[test]
fn switching_one_of_17_lights_casts_shadows_off_gives_slot_to_17th_on_next_frame() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let pos = Vec2::new(-6.0, 0.0);
    let filler = PointLight2D::default()
        .with_range(64.0)
        .and_then(|l| l.with_intensity(0.0))
        .unwrap();
    let visible = PointLight2D::default()
        .with_range(64.0)
        .and_then(|l| l.with_intensity(20.0))
        .unwrap();

    let mut lights = Vec::with_capacity(SHADOW_LIGHT_SOFT_CAP + 1);
    for _ in 0..SHADOW_LIGHT_SOFT_CAP {
        lights.push((pos, filler.clone()));
    }
    lights.push((pos, visible));

    let (mut app, output, entities) = build_shadow_scene(&gpu, vertical_wall(), &lights);

    let frame1 = step_and_read(&mut app, &gpu, output);
    assert!(
        pixel(&frame1, 44, 32)[0] > 60,
        "frame 1: 17th light must be unshadowed while the first 16 occupy all shadow slots: right={:?}",
        pixel(&frame1, 44, 32)
    );

    app.world
        .get_component_mut::<PointLight2D>(entities[0])
        .unwrap()
        .set_casts_shadows(false);

    let frame2 = step_and_read(&mut app, &gpu, output);
    assert!(
        pixel(&frame2, 20, 32)[0] > 60 && pixel(&frame2, 44, 32)[0] <= 1,
        "frame 2: turning one light's casts_shadows off must give the freed slot to the 17th light: \
         left={:?}, right={:?}",
        pixel(&frame2, 20, 32),
        pixel(&frame2, 44, 32)
    );
}

#[test]
fn runtime_and_inspector_shadow_changes_show_on_next_frame() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let pos = Vec2::new(-10.0, 0.0);
    let half_wall = vec![
        Vec2::new(-1.0, -20.0),
        Vec2::new(1.0, -20.0),
        Vec2::new(1.0, 0.0),
        Vec2::new(-1.0, 0.0),
    ];
    let base = PointLight2D::default()
        .with_range(64.0)
        .and_then(|l| l.with_intensity(25.0))
        .unwrap();

    let unshadowed = render_shadow_scene(&gpu, Vec::new(), &[(pos, base.clone())]);
    let (mut app, output, entities) = build_shadow_scene(&gpu, half_wall, &[(pos, base)]);
    let light = entities[0];

    // Frame 1: default hard full shadow.
    let frame1 = step_and_read(&mut app, &gpu, output);
    assert!(pixel(&frame1, 52, 44)[0] <= 1, "frame 1 must be fully shadowed");

    // Frame 2: runtime script setter lowers shadow_strength to 0.5.
    app.world
        .get_component_mut::<PointLight2D>(light)
        .unwrap()
        .set_shadow_strength(0.5)
        .unwrap();
    let frame2 = step_and_read(&mut app, &gpu, output);
    let ratio2 = srgb_to_linear(pixel(&frame2, 52, 44)[0]) / srgb_to_linear(pixel(&unshadowed, 52, 44)[0]);
    assert!(
        (ratio2 - 0.5).abs() < 0.05,
        "frame 2 runtime shadow_strength=0.5 must show immediately: ratio={ratio2:.4}"
    );

    // Frame 3: runtime script setter enables shadow_softness = 1.0 at full strength.
    {
        let mut comp = app.world.get_component_mut::<PointLight2D>(light).unwrap();
        comp.set_shadow_strength(1.0).unwrap();
        comp.set_shadow_softness(1.0).unwrap();
    }
    let frame3 = step_and_read(&mut app, &gpu, output);
    let soft_mid = (16..=48)
        .map(|y| srgb_to_linear(pixel(&frame3, 52, y)[0]) / srgb_to_linear(pixel(&unshadowed, 52, y)[0]))
        .filter(|&v| v > 0.1 && v < 0.9)
        .count();
    assert!(
        soft_mid >= 4,
        "frame 3 runtime shadow_softness=1.0 must feather the edge immediately: soft_mid={soft_mid}"
    );

    // Frame 4: Inspector edit through NodeComponentRegistry turns CastsShadows off.
    let deserialize = app
        .world
        .resource::<NodeComponentRegistry>()
        .get_by_name("PointLight2D")
        .unwrap()
        .deserialize_fn
        .clone();
    let mut table = Table::new();
    table.insert("Range".into(), Value::Float(64.0));
    table.insert("Intensity".into(), Value::Float(25.0));
    table.insert("CastsShadows".into(), Value::Boolean(false));
    table.insert("ShadowStrength".into(), Value::Float(1.0));
    table.insert("ShadowSoftness".into(), Value::Float(0.0));
    (deserialize)(&mut app.world, light, &Value::Table(table)).unwrap();

    let frame4 = step_and_read(&mut app, &gpu, output);
    assert!(
        pixel(&frame4, 52, 44)[0].abs_diff(pixel(&unshadowed, 52, 44)[0]) <= 1,
        "frame 4 Inspector CastsShadows=false must show on the next frame: got {:?}, want {:?}",
        pixel(&frame4, 52, 44),
        pixel(&unshadowed, 52, 44)
    );
}

#[test]
fn tilemap_same_as_collision_and_flipped_custom_occluders_cast_2d_shadows() {
    use acacia_core::{AssetId, RectInt};
    use acacia_loader::Handle;
    use acacia_tilemap::{
        TileCell2D, TileCollision2D, TileData2D, TileDef2D, TileOccluder2D, Tilemap2D, TilemapPlugin2D,
    };
    use glam::UVec2;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    let light_pos = Vec2::new(-10.0, 0.0);
    let light = PointLight2D::default()
        .with_range(64.0)
        .and_then(|l| l.with_intensity(20.0))
        .unwrap();

    // Scene 1: 1x8 wall of 4x4 SameAsCollision tiles across x in [-2, 2], y in [-16, 16].
    let (mut app, output, _) = build_shadow_scene(&gpu, Vec::new(), &[(light_pos, light.clone())]);
    app.add_plugin(TilemapPlugin2D);
    let wall_atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
    let mut wall_def = TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(4.0)));
    wall_def.collision = Some(TileCollision2D::Full);
    wall_def.occluder = Some(TileOccluder2D::SameAsCollision);
    let wall_tileset = loaded(acacia_tilemap::engine::tilemap2d::new_tileset_2d(
        wall_atlas,
        UVec2::splat(4),
        vec![wall_def],
    ));
    let wall_map = app.world.spawn();
    let wall_tf = Transform2D::identity().with_local_position(Vector2::new(-2.0, -16.0));
    app.world.add_component(wall_map, wall_tf);
    app.world.add_component(wall_map, wall_tf.to_world());
    app.world.add_component(
        wall_map,
        Tilemap2D::default()
            .with_tileset_handle(wall_tileset)
            .with_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()))
            .with_cells(
                TileData2D::new(
                    RectInt::new(Vector2Int::ZERO, Vector2Int::new(1, 8)),
                    vec![TileCell2D::new(0); 8],
                )
                .unwrap(),
            ),
    );

    let wall_frame = step_and_read(&mut app, &gpu, output);
    assert!(
        pixel(&wall_frame, 20, 32)[0] > 60 && pixel(&wall_frame, 44, 32)[0] <= 1,
        "SameAsCollision tile wall must shadow behind wall: left={:?}, right={:?}",
        pixel(&wall_frame, 20, 32),
        pixel(&wall_frame, 44, 32)
    );

    // Erase the two middle wall tiles so light shines through the gap while
    // top and bottom wall segments keep casting shadows.
    {
        let mut map = app.world.get_component_mut::<Tilemap2D>(wall_map).unwrap();
        map.set_tile(Vector2Int::new(0, 3), TileCell2D::EMPTY).unwrap();
        map.set_tile(Vector2Int::new(0, 4), TileCell2D::EMPTY).unwrap();
    }
    let gap_frame = step_and_read(&mut app, &gpu, output);
    assert!(
        pixel(&gap_frame, 44, 32)[0] > 60 && pixel(&gap_frame, 44, 14)[0] <= 1 && pixel(&gap_frame, 44, 50)[0] <= 1,
        "erasing middle wall tiles must open a lit gap while top/bottom remain shadowed: \
         mid={:?}, top={:?}, bottom={:?}",
        pixel(&gap_frame, 44, 32),
        pixel(&gap_frame, 44, 14),
        pixel(&gap_frame, 44, 50)
    );

    // Scene 2: single 4x16 tile at (-2, -8) with a custom polygon covering only
    // its bottom half [0, 0]..[4, 8], then flipped vertically on frame 2.
    let (mut app, output, _) = build_shadow_scene(&gpu, Vec::new(), &[(light_pos, light)]);
    app.add_plugin(TilemapPlugin2D);
    let custom_atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
    let mut half_def = TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::new(4.0, 16.0)));
    half_def.occluder = Some(TileOccluder2D::Polygons(vec![vec![
        Vec2::new(0.0, 0.0),
        Vec2::new(4.0, 0.0),
        Vec2::new(4.0, 8.0),
        Vec2::new(0.0, 8.0),
    ]]));
    let custom_tileset = loaded(acacia_tilemap::engine::tilemap2d::new_tileset_2d(
        custom_atlas,
        UVec2::new(4, 16),
        vec![half_def],
    ));
    let custom_map = app.world.spawn();
    let custom_tf = Transform2D::identity().with_local_position(Vector2::new(-2.0, -8.0));
    app.world.add_component(custom_map, custom_tf);
    app.world.add_component(custom_map, custom_tf.to_world());
    app.world.add_component(
        custom_map,
        Tilemap2D::default()
            .with_tileset_handle(custom_tileset)
            .with_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()))
            .with_cells(
                TileData2D::new(
                    RectInt::new(Vector2Int::ZERO, Vector2Int::ONE),
                    vec![TileCell2D::new(0)],
                )
                .unwrap(),
            ),
    );

    let unflipped = step_and_read(&mut app, &gpu, output);
    assert!(
        pixel(&unflipped, 44, 24)[0] > 60 && pixel(&unflipped, 44, 40)[0] <= 1,
        "bottom-half custom occluder must leave upper probe lit and shadow lower probe: \
         upper={:?}, lower={:?}",
        pixel(&unflipped, 44, 24),
        pixel(&unflipped, 44, 40)
    );

    app.world
        .get_component_mut::<Tilemap2D>(custom_map)
        .unwrap()
        .set_tile(Vector2Int::ZERO, TileCell2D::transformed(0, false, true, false))
        .unwrap();
    let flipped = step_and_read(&mut app, &gpu, output);
    assert!(
        pixel(&flipped, 44, 24)[0] <= 1 && pixel(&flipped, 44, 40)[0] > 60,
        "vertically flipped custom occluder must shadow upper probe and light lower probe: \
         upper={:?}, lower={:?}",
        pixel(&flipped, 44, 24),
        pixel(&flipped, 44, 40)
    );
}
