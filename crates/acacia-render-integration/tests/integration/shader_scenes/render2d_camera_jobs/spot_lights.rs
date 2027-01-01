//! 2D spot light rendering: cone aiming (`WorldTransform2D::right()`),
//! rotated parent and negative scale handling, wide-angle PI parity with
//! `PointLight2D`, zero light outside the cone with bands + dither, shadow
//! strength/softness, and the shared 16-slot shadow budget with `PointLight2D`.

use acacia_core::engine::ToScript;
use std::f32::consts::{FRAC_PI_2, PI};

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_core::{Color, Entity, Rect, Vector2};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::{Children, Parent, Transform2D};
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, GpuTextureId};
use acacia_light2d::frame_prep::SHADOW_LIGHT_SOFT_CAP;
use acacia_light2d::{AmbientLight, LightPlugin2D, PointLight2D, ShadowCaster, SpotLight2D};
use acacia_node::NodePlugin;
use acacia_render::{AcaciaRenderer, CameraClearMode};
use acacia_render2d::{RenderPlugin2D, SpritePlugin, SpriteRenderer};
use acacia_rhi::TextureFormat;
use acacia_shader_groups::CrateRegistry;
use glam::Vec2;

use acacia_shader_test_support::{SIZE, loaded};

use super::super::render2d_frame::{RENDER2D_REGISTRIES, atlas, render2d_resources};
use super::{camera, camera_app_from, spawn_camera};

const GREY: u8 = 128;

fn build_spot_app(gpu: &GpuDevice, caster_shape: Vec<Vec2>) -> (App, GpuTextureId) {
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

    if !caster_shape.is_empty() {
        let caster = app.world.spawn();
        let caster_tf = Transform2D::identity();
        app.world.add_component(caster, caster_tf);
        app.world.add_component(caster, caster_tf.to_world());
        app.world.add_component(
            caster,
            ShadowCaster::default().with_shape(caster_shape.to_script()).unwrap(),
        );
    }

    (app, output)
}

fn step_and_read(app: &mut App, gpu: &GpuDevice, output: GpuTextureId) -> Vec<u8> {
    app.run_frame(FrameExecution::UpdateAndRender);
    app.world
        .resource::<acacia_render::FrameTarget>()
        .render_result()
        .expect("2D spot light test frame must render");
    let textures = app.world.resource::<acacia_gpu::TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ))
}

fn spawn_spot(app: &mut App, tf: Transform2D, light: SpotLight2D) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(entity, tf);
    app.world.add_component(entity, tf.to_world());
    app.world.add_component(entity, light);
    entity
}

fn spawn_point(app: &mut App, tf: Transform2D, light: PointLight2D) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(entity, tf);
    app.world.add_component(entity, tf.to_world());
    app.world.add_component(entity, light);
    entity
}

fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let start = ((y * SIZE + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

fn srgb_to_linear(value: u8) -> f32 {
    let c = value as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn vertical_wall() -> Vec<Vec2> {
    vec![
        Vec2::new(-2.0, -16.0),
        Vec2::new(2.0, -16.0),
        Vec2::new(2.0, 16.0),
        Vec2::new(-2.0, 16.0),
    ]
}

#[test]
fn spot_light_2d_aims_along_right_with_rotated_parent_and_negative_scale() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let spot = SpotLight2D::default()
        .with_radius(48.0)
        .and_then(|l| l.with_intensity(20.0))
        .and_then(|l| l.with_inner_angle(0.2))
        .and_then(|l| l.with_outer_angle(0.45))
        .unwrap();

    // Rotation 0 aims along local +X: right side (48, 32) lit, left (16, 32) and top (32, 16) dark.
    let (mut app, output) = build_spot_app(&gpu, Vec::new());
    spawn_spot(&mut app, Transform2D::identity(), spot.clone());
    let base_pixels = step_and_read(&mut app, &gpu, output);
    assert!(
        pixel(&base_pixels, 48, 32)[0] > 60,
        "spot light at rotation 0 must light +X: got {:?}",
        pixel(&base_pixels, 48, 32)
    );
    assert!(
        pixel(&base_pixels, 16, 32)[0] <= 1 && pixel(&base_pixels, 32, 16)[0] <= 1,
        "spot light at rotation 0 must stay dark behind and sideways: left={:?}, top={:?}",
        pixel(&base_pixels, 16, 32),
        pixel(&base_pixels, 32, 16)
    );

    // Negative scale on the light node must not flip or change the light's aim.
    for scale in [Vec2::new(-1.0, 1.0), Vec2::new(1.0, -1.0), Vec2::new(-2.0, -1.5)] {
        let (mut scaled_app, scaled_out) = build_spot_app(&gpu, Vec::new());
        spawn_spot(
            &mut scaled_app,
            Transform2D::identity().with_local_scale(scale.to_script()),
            spot.clone(),
        );
        let scaled_pixels = step_and_read(&mut scaled_app, &gpu, scaled_out);
        assert_eq!(
            scaled_pixels, base_pixels,
            "negative scale {scale:?} on SpotLight2D node must not alter its lighting direction"
        );
    }

    // Rotated parent (+PI/2) aims child SpotLight2D (local rotation 0) along +Y (top of image).
    let (mut parent_app, parent_out) = build_spot_app(&gpu, Vec::new());
    let parent = parent_app.world.spawn();
    let parent_tf = Transform2D::identity().with_local_rotation(FRAC_PI_2);
    parent_app.world.add_component(parent, parent_tf);
    parent_app.world.add_component(parent, parent_tf.to_world());
    let child = spawn_spot(&mut parent_app, Transform2D::identity(), spot);
    parent_app.world.add_component(child, Parent(parent));
    parent_app.world.add_component(parent, Children(vec![child].into()));
    let rotated_pixels = step_and_read(&mut parent_app, &gpu, parent_out);
    assert!(
        pixel(&rotated_pixels, 32, 16)[0] > 60,
        "rotated parent (+PI/2) must aim SpotLight2D along +Y (top): got {:?}",
        pixel(&rotated_pixels, 32, 16)
    );
    assert!(
        pixel(&rotated_pixels, 48, 32)[0] <= 1 && pixel(&rotated_pixels, 32, 48)[0] <= 1,
        "rotated parent (+PI/2) must leave +X and -Y dark: right={:?}, bottom={:?}",
        pixel(&rotated_pixels, 48, 32),
        pixel(&rotated_pixels, 32, 48)
    );
}

#[test]
fn spot_light_2d_outside_cone_is_unlit_even_with_bands_and_dither() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let ambient = AmbientLight::default()
        .with_color(Color::new(0.3, 0.4, 0.5, 1.0))
        .and_then(|l| l.with_intensity(0.5))
        .unwrap();

    // Baseline scene with only ambient light (the picture without the spot light).
    let (mut base_app, base_out) = build_spot_app(&gpu, vertical_wall());
    let base_amb = base_app.world.spawn();
    base_app.world.add_component(base_amb, ambient.clone());
    let without_spot = step_and_read(&mut base_app, &gpu, base_out);

    // Same scene plus a banded, fully-dithered spot light aiming +X with outer_angle = 0.4 rad.
    let outer = 0.4_f32;
    let spot = SpotLight2D::default()
        .with_radius(64.0)
        .and_then(|l| l.with_intensity(25.0))
        .and_then(|l| l.with_inner_angle(0.2))
        .and_then(|l| l.with_outer_angle(outer))
        .map(|l| l.with_falloff_bands(4))
        .and_then(|l| l.with_dither(1.0))
        .unwrap();
    let (mut spot_app, spot_out) = build_spot_app(&gpu, vertical_wall());
    let spot_amb = spot_app.world.spawn();
    spot_app.world.add_component(spot_amb, ambient);
    spawn_spot(&mut spot_app, Transform2D::identity(), spot);
    let with_spot = step_and_read(&mut spot_app, &gpu, spot_out);

    // Verify the cone actually lights pixels inside it (ahead on +X, before wall or beside it).
    assert!(
        pixel(&with_spot, 52, 32)[0] == pixel(&without_spot, 52, 32)[0],
        "occluded pixel behind wall must stay at ambient"
    );
    // Test a pixel clearly inside the cone without wall occlusion by using an empty-wall scene too.
    let (mut open_app, open_out) = build_spot_app(&gpu, Vec::new());
    let open_amb = open_app.world.spawn();
    open_app.world.add_component(
        open_amb,
        AmbientLight::default()
            .with_color(Color::new(0.3, 0.4, 0.5, 1.0))
            .and_then(|l| l.with_intensity(0.5))
            .unwrap(),
    );
    spawn_spot(
        &mut open_app,
        Transform2D::identity(),
        SpotLight2D::default()
            .with_radius(64.0)
            .and_then(|l| l.with_intensity(25.0))
            .and_then(|l| l.with_inner_angle(0.2))
            .and_then(|l| l.with_outer_angle(outer))
            .map(|l| l.with_falloff_bands(4))
            .and_then(|l| l.with_dither(1.0))
            .unwrap(),
    );
    let open_with_spot = step_and_read(&mut open_app, &gpu, open_out);
    assert!(
        pixel(&open_with_spot, 48, 32)[0] > pixel(&without_spot, 48, 32)[0] + 40,
        "inside-cone pixel must be clearly lit above ambient"
    );

    // Every pixel outside outer_angle (with a small angular margin for pixel center quantization)
    // must equal the no-light image byte-for-byte — no band/dither bleed outside the cone.
    let mut leaked = Vec::new();
    for y in 0..SIZE {
        for x in 0..SIZE {
            let world_x = (x as f32 + 0.5) - (SIZE as f32 * 0.5);
            let world_y = (SIZE as f32 * 0.5) - (y as f32 + 0.5);
            let dist = (world_x * world_x + world_y * world_y).sqrt();
            if dist < 1.0 {
                continue;
            }
            let angle = world_y.atan2(world_x).abs();
            if angle > outer + 0.02 {
                let got_wall = pixel(&with_spot, x, y);
                let got_open = pixel(&open_with_spot, x, y);
                let want = pixel(&without_spot, x, y);
                if got_wall != want || got_open != want {
                    leaked.push((x, y, got_wall, got_open, want));
                }
            }
        }
    }
    assert!(
        leaked.is_empty(),
        "banded + dithered SpotLight2D leaked light outside outer_angle on {} pixels; first few: {:?}",
        leaked.len(),
        &leaked[..leaked.len().min(8)]
    );
}

#[test]
fn spot_light_2d_wide_angle_pi_matches_point_light_pixel_for_pixel() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let pos = Vec2::new(-6.0, 0.0);
    let wall = vec![
        Vec2::new(2.0, -14.0),
        Vec2::new(4.0, -14.0),
        Vec2::new(4.0, 4.0),
        Vec2::new(2.0, 4.0),
    ];

    let point = PointLight2D::default()
        .with_color(Color::new(0.9, 0.8, 0.6, 1.0))
        .and_then(|l| l.with_intensity(20.0))
        .and_then(|l| l.with_radius(64.0))
        .and_then(|l| l.with_falloff(1.5))
        .map(|l| l.with_falloff_bands(4))
        .and_then(|l| l.with_dither(0.75))
        .and_then(|l| l.with_shadow_strength(0.8))
        .and_then(|l| l.with_shadow_softness(0.6))
        .unwrap();
    let spot = SpotLight2D::default()
        .with_color(Color::new(0.9, 0.8, 0.6, 1.0))
        .and_then(|l| l.with_intensity(20.0))
        .and_then(|l| l.with_radius(64.0))
        .and_then(|l| l.with_falloff(1.5))
        .and_then(|l| l.with_outer_angle(PI))
        .and_then(|l| l.with_inner_angle(PI))
        .map(|l| l.with_falloff_bands(4))
        .and_then(|l| l.with_dither(0.75))
        .and_then(|l| l.with_shadow_strength(0.8))
        .and_then(|l| l.with_shadow_softness(0.6))
        .unwrap();

    let (mut point_app, point_out) = build_spot_app(&gpu, wall.clone());
    spawn_point(
        &mut point_app,
        Transform2D::identity().with_local_position(pos.to_script()),
        point,
    );
    let point_pixels = step_and_read(&mut point_app, &gpu, point_out);

    let (mut spot_app, spot_out) = build_spot_app(&gpu, wall);
    spawn_spot(
        &mut spot_app,
        Transform2D::identity().with_local_position(pos.to_script()),
        spot,
    );
    let spot_pixels = step_and_read(&mut spot_app, &gpu, spot_out);

    assert!(
        pixel(&spot_pixels, 10, 32)[0] > 40,
        "pixel directly behind wide-angle PI spot light must be lit: got {:?}",
        pixel(&spot_pixels, 10, 32)
    );
    assert_eq!(
        spot_pixels, point_pixels,
        "SpotLight2D with inner = outer = PI must match PointLight2D pixel-for-pixel with shadows and bands"
    );
}

#[test]
fn spot_light_2d_casts_soft_shadows_and_shares_16_slot_budget_with_point_lights() {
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
    let make_spot = |strength: f32, softness: f32| {
        SpotLight2D::default()
            .with_radius(64.0)
            .and_then(|l| l.with_intensity(25.0))
            .and_then(|l| l.with_outer_angle(1.2))
            .and_then(|l| l.with_inner_angle(0.9))
            .and_then(|l| l.with_shadow_strength(strength))
            .and_then(|l| l.with_shadow_softness(softness))
            .unwrap()
    };

    let render = |wall: Vec<Vec2>, light: SpotLight2D| {
        let (mut app, out) = build_spot_app(&gpu, wall);
        spawn_spot(
            &mut app,
            Transform2D::identity().with_local_position(pos.to_script()),
            light,
        );
        step_and_read(&mut app, &gpu, out)
    };

    let unshadowed = render(Vec::new(), make_spot(1.0, 0.0));
    let half = render(half_wall.clone(), make_spot(0.5, 0.0));
    let soft = render(half_wall.clone(), make_spot(1.0, 1.0));
    let col = 52;
    let ratio = srgb_to_linear(pixel(&half, col, 44)[0]) / srgb_to_linear(pixel(&unshadowed, col, 44)[0]);
    assert!(
        (ratio - 0.5).abs() < 0.05,
        "SpotLight2D shadow_strength=0.5 must halve occluded linear light: ratio={ratio:.4}"
    );
    let soft_mid = (16..=48)
        .map(|y| srgb_to_linear(pixel(&soft, col, y)[0]) / srgb_to_linear(pixel(&unshadowed, col, y)[0]))
        .filter(|&v| v > 0.1 && v < 0.9)
        .count();
    assert!(
        soft_mid >= 4,
        "SpotLight2D shadow_softness=1.0 must produce a multi-pixel penumbra: soft_mid={soft_mid}"
    );

    // 17 mixed lights: 8 PointLight2D + 8 SpotLight2D fillers (intensity 0) + 17th visible SpotLight2D.
    let (mut mix_app, mix_out) = build_spot_app(&gpu, vertical_wall());
    let point_filler = PointLight2D::default()
        .with_radius(64.0)
        .and_then(|l| l.with_intensity(0.0))
        .unwrap();
    let spot_filler = SpotLight2D::default()
        .with_radius(64.0)
        .and_then(|l| l.with_intensity(0.0))
        .unwrap();
    let first_point = spawn_point(
        &mut mix_app,
        Transform2D::identity().with_local_position(Vector2::new(-6.0, 0.0)),
        point_filler.clone(),
    );
    for i in 1..SHADOW_LIGHT_SOFT_CAP {
        let tf = Transform2D::identity().with_local_position(Vector2::new(-6.0, 0.0));
        if i % 2 == 0 {
            spawn_point(&mut mix_app, tf, point_filler.clone());
        } else {
            spawn_spot(&mut mix_app, tf, spot_filler.clone());
        }
    }
    spawn_spot(
        &mut mix_app,
        Transform2D::identity().with_local_position(Vector2::new(-6.0, 0.0)),
        SpotLight2D::default()
            .with_radius(64.0)
            .and_then(|l| l.with_intensity(20.0))
            .and_then(|l| l.with_outer_angle(1.0))
            .and_then(|l| l.with_inner_angle(0.7))
            .unwrap(),
    );

    let frame1 = step_and_read(&mut mix_app, &gpu, mix_out);
    assert!(
        pixel(&frame1, 44, 32)[0] > 60,
        "frame 1: 17th mixed SpotLight2D must be unshadowed while first 16 point+spot hold all slots: right={:?}",
        pixel(&frame1, 44, 32)
    );

    mix_app
        .world
        .get_component_mut::<PointLight2D>(first_point)
        .unwrap()
        .set_casts_shadows(false);

    let frame2 = step_and_read(&mut mix_app, &gpu, mix_out);
    assert!(
        pixel(&frame2, 44, 32)[0] <= 1,
        "frame 2: turning off a PointLight2D's casts_shadows must hand its shared slot to the 17th SpotLight2D: \
         right={:?}",
        pixel(&frame2, 44, 32)
    );
}
