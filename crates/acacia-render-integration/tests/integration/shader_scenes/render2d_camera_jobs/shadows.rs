//! Per-light 2D shadow controls: `casts_shadows`, `shadow_strength`, and
//! `shadow_softness` rendered through the 2D shadow and lighting passes.

use acacia_app::{DefaultPlugins, FrameExecution};
use acacia_core::Rect;
use acacia_ecs::Transform2D;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice};
use acacia_light2d::frame_prep::SHADOW_LIGHT_SOFT_CAP;
use acacia_light2d::{LightPlugin2D, PointLight2D, ShadowCaster};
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

fn render_shadow_scene(gpu: &GpuDevice, caster_shape: Vec<Vec2>, lights: &[(Vec2, PointLight2D)]) -> Vec<u8> {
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
        Rect::from_min_max(Vec2::ZERO, Vec2::splat(SIZE as f32)),
        Vec2::splat(0.5),
        1.0,
    ));
    let bg = app.world.spawn();
    app.world.add_component(bg, SpriteRenderer::new(bg_sprite));
    app.world.add_component(bg, WorldTransform2D::default());

    let caster = app.world.spawn();
    let caster_tf = Transform2D::identity();
    app.world.add_component(caster, caster_tf);
    app.world.add_component(caster, caster_tf.to_world());
    app.world
        .add_component(caster, ShadowCaster::default().with_shape(caster_shape).unwrap());

    for (pos, light) in lights {
        let entity = app.world.spawn();
        let tf = Transform2D::identity().with_local_position(*pos);
        app.world.add_component(entity, tf);
        app.world.add_component(entity, tf.to_world());
        app.world.add_component(entity, light.clone());
    }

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
        .with_radius(64.0)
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
        .with_radius(64.0)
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
            .with_radius(64.0)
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
            .with_radius(64.0)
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
