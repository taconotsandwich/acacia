//! 2D lighting lights the sprites in linear light and stores the result as
//! its target's format does, so a lit sprite shows the same colour in every
//! window.

use acacia_app::App;
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, TextureFormat, TextureHandle};
use acacia_light2d::{AmbientLight2D, LightPlugin2D};
use acacia_render::{CameraClearMode, RenderPipeline};
use acacia_render2d::{Rect2, Sprite, SpriteRenderer};
use acacia_shader_aot::CrateRegistry;
use glam::{Vec2, Vec3};

use super::super::render2d_frame::{
    add_render2d_plugins, atlas, loaded, render2d_resources, RENDER2D_REGISTRIES, SIZE,
};
use super::post_chain::{linear_to_srgb, srgb_to_linear};
use super::{camera, camera_app_from, render, spawn_camera};

/// An sRGB grey, as an atlas texel.
const GREY: u8 = 128;

/// The windows a lit sprite draws into: one that encodes to sRGB on store and
/// one that stores what it is given.
const WINDOW_FORMATS: [TextureFormat; 2] =
    [TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgba8Unorm];

/// A 2D app with 2D lighting and a sprite of [`GREY`] covering the view of
/// its one `Camera2D`, rendering into a 64x64 window of `format`.
fn lit_app(gpu: &GpuDevice, format: TextureFormat) -> (App, TextureHandle) {
    let registries: Vec<CrateRegistry> = RENDER2D_REGISTRIES
        .iter()
        .copied()
        .chain([(
            "acacia-light2d",
            acacia_light2d::shader_registry::VARIANT_SETS,
        )])
        .collect();
    let mut app = render2d_resources(gpu, &registries, RenderPipeline::new());
    // The lighting plugin creates its light buffer in these stores, and goes
    // before the 2D plugins so they feed it the sprites.
    app.add_resource(BufferStore::new());
    app.add_resource(BindGroupStore::new());
    app.add_plugin(LightPlugin2D);
    add_render2d_plugins(&mut app);
    let atlas = atlas(&mut app, gpu, [GREY, GREY, GREY, 255]);
    let sprite = loaded(Sprite::from_atlas(
        atlas,
        Rect2::new(Vec2::ZERO, Vec2::splat(SIZE as f32)),
        Vec2::splat(0.5),
        1.0,
    ));
    let entity = app.world.spawn();
    app.world.add_component(entity, SpriteRenderer::new(sprite));
    app.world
        .add_component(entity, GlobalTransform2D::default());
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

/// The byte a window stores for [`GREY`] lit by `light`, a linear factor.
fn lit_grey(light: f32) -> [u8; 4] {
    let lit = srgb_to_linear(GREY as f32 / 255.0) * light;
    let value = (linear_to_srgb(lit) * 255.0).round() as u8;
    [value, value, value, 255]
}

/// Check the middle pixel of `pixels`, from a window of `format`.
fn assert_middle(pixels: &[u8], format: TextureFormat, want: [u8; 4]) {
    let start = ((SIZE / 2 * SIZE + SIZE / 2) * 4) as usize;
    let got = &pixels[start..start + 4];
    assert!(
        got.iter()
            .zip(want)
            .all(|(got, want)| got.abs_diff(want) <= 1),
        "{format:?} window: got {got:?}, want {want:?}"
    );
}

#[test]
fn a_lit_sprite_with_no_light_keeps_its_colour_in_every_window() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in WINDOW_FORMATS {
        let (mut app, output) = lit_app(&gpu, format);

        let pixels = render(&mut app, &gpu, output);

        assert_middle(&pixels, format, lit_grey(1.0));
    }
}

#[test]
fn a_2d_light_scales_the_linear_light_of_a_sprite_in_every_window() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in WINDOW_FORMATS {
        let (mut app, output) = lit_app(&gpu, format);
        let light = app.world.spawn();
        app.world.add_component(
            light,
            AmbientLight2D {
                color: Vec3::ONE,
                intensity: 0.5,
            },
        );

        let pixels = render(&mut app, &gpu, output);

        assert_middle(&pixels, format, lit_grey(0.5));
    }
}
