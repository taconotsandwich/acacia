//! 2D lighting lights the sprites in linear light and stores the result as
//! its target's format does, so a lit sprite shows the same colour in every
//! window.

use acacia_app::App;
use acacia_core::{Color, Rect};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, GpuTextureId};
use acacia_light2d::{AmbientLight, DirectionalLight2D, LightPlugin2D, PointLight2D};
use acacia_render::{AcaciaRenderer, CameraClearMode, Graphics};
use acacia_render2d::{Sprite, SpriteRenderer};
use acacia_rhi::TextureFormat;
use acacia_shader_groups::CrateRegistry;
use glam::Vec2;

use acacia_shader_test_support::{SIZE, loaded, texture};

use super::super::render2d_frame::{RENDER2D_REGISTRIES, add_render2d_plugins, atlas, render2d_resources, spawn_tile};
use super::output_stage::shown;
use super::post_chain::{linear_to_srgb, srgb_to_linear};
use super::{assert_pixels, camera, camera_app_from, render, spawn_camera};

/// An sRGB grey, as an atlas texel.
const GREY: u8 = 128;

/// The windows a lit sprite draws into: one that encodes to sRGB on store and
/// one that stores what it is given.
const WINDOW_FORMATS: [TextureFormat; 2] = [TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgba8Unorm];

/// A 2D app with 2D lighting and a sprite of [`GREY`] covering the view of
/// its one `Camera2D`, rendering into a 64x64 window of `format`.
fn lit_app(gpu: &GpuDevice, format: TextureFormat) -> (App, GpuTextureId) {
    let (mut app, output) = lit_app_without_camera(gpu, format);
    spawn_full_camera(&mut app);
    (app, output)
}

/// A `Camera2D` that sees world [-32, 32] on both axes in all of the window.
fn spawn_full_camera(app: &mut App) {
    spawn_camera(
        app,
        camera(
            0,
            [0.0, 0.0, 1.0, 1.0],
            CameraClearMode::SolidColor,
            [0.0, 0.0, 0.0, 1.0],
        ),
        Vec2::ZERO,
    );
}

/// [`lit_app`] with no camera yet.
fn lit_app_without_camera(gpu: &GpuDevice, format: TextureFormat) -> (App, GpuTextureId) {
    let (mut app, output) = lit_scene(gpu, format);
    let atlas = atlas(&mut app, gpu, [GREY, GREY, GREY, 255]);
    let sprite = loaded(Sprite::from_atlas(
        atlas,
        Rect::from_min_max(Vec2::ZERO, Vec2::splat(SIZE as f32)),
        Vec2::splat(0.5),
        1.0,
    ));
    let entity = app.world.spawn();
    app.world.add_component(entity, SpriteRenderer::new(sprite));
    app.world.add_component(entity, WorldTransform2D::default());
    (app, output)
}

/// A 2D app with 2D lighting, nothing to draw and no camera, rendering into a
/// 64x64 window of `format`, with the shaders of the output stage.
fn lit_scene(gpu: &GpuDevice, format: TextureFormat) -> (App, GpuTextureId) {
    let registries: Vec<CrateRegistry> = RENDER2D_REGISTRIES
        .iter()
        .copied()
        .chain([
            ("acacia-light2d", acacia_light2d::shader_registry::VARIANT_SETS),
            ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ])
        .collect();
    let mut app = render2d_resources(gpu, &registries, AcaciaRenderer::new());
    // The lighting plugin creates its light buffer in these stores, and goes
    // before the 2D plugins so they feed it the sprites.
    app.add_resource(BufferStore::new());
    app.add_resource(BindGroupStore::new());
    app.add_plugin(LightPlugin2D);
    add_render2d_plugins(&mut app);
    camera_app_from(gpu, app, format)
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
        got.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= 1),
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
fn a_lit_sprite_is_shown_once_at_the_brightness_in_every_window() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in WINDOW_FORMATS {
        let (mut app, output) = lit_app(&gpu, format);
        let pixels = render(&mut app, &gpu, output);
        assert_middle(&pixels, format, lit_grey(1.0));
        let middle = ((SIZE / 2 * SIZE + SIZE / 2) * 4) as usize;
        let drawn: [u8; 4] = pixels[middle..middle + 4].try_into().unwrap();

        let mut graphics = Graphics::default();
        graphics.set_brightness(2.0).expect("a brightness above zero");
        app.world.insert_resource(graphics);
        let pixels = render(&mut app, &gpu, output);

        assert_middle(&pixels, format, shown(drawn, None, 2.0));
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
        app.world
            .add_component(light, AmbientLight::default().with_intensity(0.5).unwrap());

        let pixels = render(&mut app, &gpu, output);

        assert_middle(&pixels, format, lit_grey(0.5));
    }
}

/// The frame of a flat sprite under each kind of 2D light of `color`, with the
/// share of the light that reaches the sprite at the middle of the view.
fn middle_of_each_light(gpu: &GpuDevice, format: TextureFormat, color: Color) -> [(&'static str, f32, Vec<u8>); 3] {
    let render_lit_by = |add_light: &dyn Fn(&mut App, acacia_ecs::Entity)| {
        let (mut app, output) = lit_app(gpu, format);
        let light = app.world.spawn();
        app.world.add_component(light, WorldTransform2D::default());
        add_light(&mut app, light);
        render(&mut app, gpu, output)
    };
    let ambient = render_lit_by(&|app, light| {
        app.world
            .add_component(light, AmbientLight::default().with_color(color).unwrap());
    });
    let directional = render_lit_by(&|app, light| {
        app.world.add_component(
            light,
            DirectionalLight2D::default()
                .with_direction(Vec2::X)
                .and_then(|light| light.with_color(color))
                .unwrap(),
        );
    });
    // Far wider than the distance of a pixel's middle from the light, which
    // hangs one unit over the sprite and half a pixel off that middle.
    let point = render_lit_by(&|app, light| {
        app.world.add_component(
            light,
            PointLight2D::default()
                .with_radius(1.0e4)
                .and_then(|light| light.with_color(color))
                .unwrap(),
        );
    });
    [
        ("ambient", 1.0, ambient),
        ("directional", std::f32::consts::FRAC_1_SQRT_2, directional),
        ("point", 1.0 / 1.5_f32.sqrt(), point),
    ]
}

#[test]
fn a_tinted_2d_light_shines_in_the_linear_light_of_its_color() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let channels = [1.0, 0.5, 0.25];
    let color = Color::new(channels[0], channels[1], channels[2], 1.0);
    for format in WINDOW_FORMATS {
        for (kind, factor, pixels) in middle_of_each_light(&gpu, format, color) {
            let [red, green, blue] = channels.map(|channel| lit_grey(factor * srgb_to_linear(channel))[0]);
            eprintln!("{kind}: want {:?}", [red, green, blue]);
            assert_middle(&pixels, format, [red, green, blue, 255]);
        }
    }
}

#[test]
fn a_white_2d_light_shines_with_its_intensity_alone() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in WINDOW_FORMATS {
        for (kind, factor, pixels) in middle_of_each_light(&gpu, format, Color::WHITE) {
            eprintln!("{kind}: want {:?}", lit_grey(factor));
            assert_middle(&pixels, format, lit_grey(factor));
        }
    }
}

/// The column of the brightest pixel in row `y` of `pixels`, from `start` on.
fn brightest_column(pixels: &[u8], y: u32, start: u32) -> u32 {
    (start..SIZE)
        .max_by_key(|&x| {
            let red = pixels[((y * SIZE + x) * 4) as usize];
            // The first of equally bright pixels.
            (red, std::cmp::Reverse(x))
        })
        .unwrap()
}

#[test]
fn a_lit_camera2d_lights_only_its_viewport_and_places_its_lights_there() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
    const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
    // The lit camera clears the whole window when it renders first, and
    // only its viewport after a camera that drew the rest.
    for camera_before in [false, true] {
        let (mut app, output) = lit_app_without_camera(&gpu, TextureFormat::Rgba8UnormSrgb);
        if camera_before {
            // Sees nothing of the sprite.
            spawn_camera(
                &mut app,
                camera(0, [0.0, 0.0, 1.0, 1.0], CameraClearMode::SolidColor, BLUE),
                Vec2::splat(1000.0),
            );
        }
        // The right half of the window, seeing world x in [-16, 16].
        spawn_camera(
            &mut app,
            camera(1, [0.5, 0.0, 0.5, 1.0], CameraClearMode::SolidColor, RED),
            Vec2::ZERO,
        );
        // Lights world x in [-16, 0], centred on the window column 40.
        let light = app.world.spawn();
        app.world
            .add_component(light, PointLight2D::default().with_radius(8.0).unwrap());
        app.world.add_component(
            light,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vec2::new(-8.0, 0.0))
                .to_world(),
        );

        let pixels = render(&mut app, &gpu, output);

        let left = if camera_before {
            [0, 0, 255, 255]
        } else {
            [255, 0, 0, 255]
        };
        // The light reaches no sprite at world x = 8.
        assert_pixels(&pixels, &[(16, 32, left), (56, 32, [0, 0, 0, 255])]);
        let brightest = brightest_column(&pixels, 32, SIZE / 2);
        assert!(
            (39..=40).contains(&brightest),
            "camera before: {camera_before}: the light is brightest at column {brightest}"
        );
    }
}

#[test]
fn a_lit_camera2d_lights_its_tiles_as_its_sprites() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in WINDOW_FORMATS {
        let (mut app, output) = lit_scene(&gpu, format);
        spawn_tile(&mut app, &gpu, [GREY, GREY, GREY, 255]);
        spawn_full_camera(&mut app);
        let ambient = app.world.spawn();
        app.world
            .add_component(ambient, AmbientLight::default().with_intensity(0.5).unwrap());
        // Lights a flat surface by the cosine of its 45 degrees to it.
        let directional = app.world.spawn();
        app.world.add_component(
            directional,
            DirectionalLight2D::default()
                .with_direction(Vec2::X)
                .and_then(|light| light.with_intensity(0.5))
                .unwrap(),
        );
        app.world.add_component(directional, WorldTransform2D::default());

        let pixels = render(&mut app, &gpu, output);

        assert_middle(&pixels, format, lit_grey(0.5 + 0.5 * std::f32::consts::FRAC_1_SQRT_2));
    }
}

#[test]
fn each_camera2d_lights_its_own_view_with_the_lights_it_sees() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for priorities in [[0, 1], [1, 0]] {
        let (mut app, output) = lit_scene(&gpu, TextureFormat::Rgba8UnormSrgb);
        let atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
        let sprite = loaded(Sprite::from_atlas(
            atlas,
            Rect::from_min_max(Vec2::ZERO, Vec2::splat(SIZE as f32)),
            Vec2::splat(0.5),
            1.0,
        ));
        for (index, x, color) in [(0, -64.0, Color::RED), (1, 64.0, Color::BLUE)] {
            spawn_camera(
                &mut app,
                camera(
                    priorities[index],
                    [index as f32 * 0.5, 0.0, 0.5, 1.0],
                    CameraClearMode::SolidColor,
                    [0.0, 0.0, 0.0, 1.0],
                ),
                Vec2::new(x, 0.0),
            );
            let transform = acacia_ecs::Transform2D::identity()
                .with_local_position(Vec2::new(x, 0.0))
                .to_world();
            let entity = app.world.spawn();
            app.world.add_component(entity, SpriteRenderer::new(sprite.clone()));
            app.world.add_component(entity, transform);
            let light = app.world.spawn();
            app.world.add_component(
                light,
                PointLight2D::default()
                    .with_color(color)
                    .and_then(|light| light.with_radius(8.0))
                    .unwrap(),
            );
            app.world.add_component(light, transform);
        }
        let pixels = render(&mut app, &gpu, output);
        for (x, channel) in [(16, 0), (48, 2)] {
            let offset = ((32 * SIZE + x) * 4) as usize;
            let got = &pixels[offset..offset + 4];
            assert!(
                got[channel] > 90 && got[2 - channel] < 2 && got[1] < 2 && got[3] == 255,
                "priorities {priorities:?}, column {x}: got {got:?}, want the camera's own point light"
            );
        }
    }
}

#[test]
fn a_lit_camera2d_keeps_its_clear_unlit_and_replaces_the_view_it_clears() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in WINDOW_FORMATS {
        for alpha in [1.0, 0.5] {
            for camera_before in [false, true] {
                let (mut app, output) = lit_scene(&gpu, format);
                if camera_before {
                    spawn_camera(
                        &mut app,
                        camera(
                            0,
                            [0.0, 0.0, 1.0, 1.0],
                            CameraClearMode::SolidColor,
                            [0.0, 0.0, 1.0, 1.0],
                        ),
                        Vec2::splat(1000.0),
                    );
                }
                let grey = GREY as f32 / 255.0;
                spawn_camera(
                    &mut app,
                    camera(
                        1,
                        [0.5, 0.0, 0.5, 1.0],
                        CameraClearMode::SolidColor,
                        [grey, grey, grey, alpha],
                    ),
                    Vec2::ZERO,
                );
                let light = app.world.spawn();
                app.world
                    .add_component(light, AmbientLight::default().with_intensity(0.25).unwrap());
                let pixels = render(&mut app, &gpu, output);
                let clear = [GREY, GREY, GREY, (alpha * 255.0_f32).round() as u8];
                let left = if camera_before { [0, 0, 255, 255] } else { clear };
                for (x, want) in [(16, left), (48, clear)] {
                    let offset = ((32 * SIZE + x) * 4) as usize;
                    let got = &pixels[offset..offset + 4];
                    assert!(
                        got.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= 1),
                        "{format:?}, alpha {alpha}, earlier camera {camera_before}, column {x}: got {got:?}, want the unlit camera clear {want:?}"
                    );
                }
            }
        }
    }
}
#[test]
fn a_lit_camera2d_clears_in_the_format_of_the_ldr_it_lights() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in WINDOW_FORMATS {
        for ldr_format in WINDOW_FORMATS {
            let registries: Vec<CrateRegistry> = RENDER2D_REGISTRIES
                .iter()
                .copied()
                .chain([
                    ("acacia-light2d", acacia_light2d::shader_registry::VARIANT_SETS),
                    ("acacia-post", acacia_post::shader_registry::SHARED_VARIANT_SETS),
                ])
                .collect();
            let mut pipeline = AcaciaRenderer::new();
            pipeline.add_feature(Box::new(acacia_post::AcaciaCompositeFeature));
            let mut app = render2d_resources(&gpu, &registries, pipeline);
            app.world
                .resource_mut::<acacia_render::RenderTargetSettings>()
                .ldr_format = ldr_format;
            app.add_resource(BufferStore::new());
            app.add_resource(BindGroupStore::new());
            app.add_plugin(LightPlugin2D);
            add_render2d_plugins(&mut app);
            acacia_post::install_fullscreen_pipelines(&mut app.world);
            let (mut app, output) = camera_app_from(&gpu, app, format);
            let ldr = texture(
                &gpu,
                &mut app.world.resource_mut::<acacia_gpu::TextureStore>(),
                ldr_format,
            );
            let mut chain = AcaciaRenderer::new();
            chain.add_feature(Box::new(super::post_chain::CompositeLdrInput(ldr)));
            chain.add_feature(Box::new(acacia_render2d::AcaciaSpritesFeature::camera_2d_layer(
                "sprite_color",
            )));
            chain.add_feature(Box::new(acacia_light2d::AcaciaLightRenderFeature2D::with_target("ldr")));
            chain.add_feature(Box::new(acacia_post::AcaciaCompositeFeature));
            app.world
                .resource_mut::<acacia_render::CameraRenderers>()
                .insert_kind(acacia_render::CameraSourceKind::Camera2D, chain);
            let grey = GREY as f32 / 255.0;
            spawn_camera(
                &mut app,
                camera(
                    0,
                    [0.0, 0.0, 1.0, 1.0],
                    CameraClearMode::SolidColor,
                    [grey, grey, grey, 1.0],
                ),
                Vec2::ZERO,
            );
            let image = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
            let sprite = loaded(Sprite::from_atlas(
                image,
                Rect::from_min_max(Vec2::ZERO, Vec2::splat(SIZE as f32)),
                Vec2::splat(0.5),
                1.0,
            ));
            let entity = app.world.spawn();
            app.world.add_component(entity, SpriteRenderer::new(sprite));
            app.world.add_component(
                entity,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vec2::new(-32.0, 0.0))
                    .to_world(),
            );
            let light = app.world.spawn();
            app.world
                .add_component(light, AmbientLight::default().with_intensity(0.25).unwrap());
            let pixels = render(&mut app, &gpu, output);
            assert!(
                app.world
                    .resource::<acacia_render::engine::RhiRenderGraph>()
                    .has_resource("ldr"),
                "the probe must select the LDR camera chain"
            );
            let textures = app.world.resource::<acacia_gpu::TextureStore>();
            let ldr_pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
                &gpu,
                textures.texture(ldr).unwrap(),
                SIZE,
                SIZE,
            ));
            for (x, want) in [(48, [GREY, GREY, GREY, 255]), (16, lit_grey(0.25))] {
                let offset = ((32 * SIZE + x) * 4) as usize;
                let raw = if ldr_format.is_srgb() {
                    want
                } else {
                    let channel = (srgb_to_linear(want[0] as f32 / 255.0) * 255.0).round() as u8;
                    [channel, channel, channel, want[3]]
                };
                let got = &ldr_pixels[offset..offset + 4];
                assert!(
                    got.iter().zip(raw).all(|(got, want)| got.abs_diff(want) <= 1),
                    "{format:?} frame, {ldr_format:?} LDR, column {x}: got {got:?}, want linear light in the LDR attachment {raw:?}"
                );
                let got = &pixels[offset..offset + 4];
                assert!(
                    got.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= 1),
                    "{format:?} frame, {ldr_format:?} LDR, column {x}: got {got:?}, want sprites and their unlit clear encoded once {want:?}"
                );
            }
        }
    }
}
