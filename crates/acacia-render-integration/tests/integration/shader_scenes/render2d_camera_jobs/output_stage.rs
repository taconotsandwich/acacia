//! The output stage shows each frame a player sees once, at the `Graphics`
//! brightness and through the color vision filter, as the frame was drawn;
//! a render texture or an editor viewport is drawn as it is.

use std::time::{Duration, Instant};

use acacia_app::{App, FrameExecution};
use acacia_core::color::{linear_to_srgb, srgb_to_linear};
use acacia_gpu::{
    GpuDevice, GpuTextureId, ReadbackRegistry, ReadbackStatus, RuntimeRenderTextureRegistry,
    TextureFormat as GpuTextureFormat, TextureStore,
};
use acacia_render::{
    CameraClearMode, ColorVision, ColorVisionDeficiency, ColorVisionMode, FrameTarget, FrameTargetDescriptor,
    FrameTargetKind, Graphics, ScreenCaptureRequests,
};
use acacia_rhi::TextureFormat;
use acacia_shader_test_support::SIZE;
use glam::Vec2;

use super::super::render2d_frame::{RENDER2D_REGISTRIES, render2d_app, spawn_white_tile};
use super::{assert_pixels_in, camera, camera_app_from, render, spawn_camera};

mod upscale;

/// An sRGB grey of about 18% of white in linear light.
const GREY: [f32; 4] = [119.0 / 255.0, 119.0 / 255.0, 119.0 / 255.0, 1.0];
const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

/// The windows a frame is shown in: one that encodes to sRGB on store and
/// one that stores what it is given.
const WINDOW_FORMATS: [TextureFormat; 2] = [TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgba8Unorm];

/// Machado et al. (2009), deuteranopia at severity 1.0, over linear RGB.
pub(in crate::shader_scenes) const DEUTERANOPIA: [[f32; 3]; 3] = [
    [0.367322, 0.860646, -0.227968],
    [0.280085, 0.672501, 0.047413],
    [-0.011820, 0.042940, 0.968881],
];

/// The bytes a frame's bytes `drawn` are shown as through `matrix`, over
/// linear light, at `brightness`: the linear light raised to
/// `1 / brightness`.
pub(in crate::shader_scenes) fn shown(drawn: [u8; 4], matrix: Option<&[[f32; 3]; 3]>, brightness: f32) -> [u8; 4] {
    let linear = [0, 1, 2].map(|channel| srgb_to_linear(f32::from(drawn[channel]) / 255.0));
    let filtered = matrix.map_or(linear, |matrix| {
        matrix.map(|row| row[0] * linear[0] + row[1] * linear[1] + row[2] * linear[2])
    });
    let channel = |value: f32| {
        let raised = value.max(0.0).powf(brightness.recip()).min(1.0);
        (linear_to_srgb(raised) * 255.0).round() as u8
    };
    [
        channel(filtered[0]),
        channel(filtered[1]),
        channel(filtered[2]),
        drawn[3],
    ]
}

/// The bytes a frame's bytes `drawn` are shown as at `brightness`.
fn brightened(drawn: [u8; 4], brightness: f32) -> [u8; 4] {
    shown(drawn, None, brightness)
}

/// Show the frames of `world` through the simulation of deuteranopia at full
/// strength.
pub(in crate::shader_scenes) fn simulate_deuteranopia(world: &mut acacia_ecs::World) {
    let mut vision = world.resource_mut::<ColorVision>();
    vision.set_deficiency(Some(ColorVisionDeficiency::Deuteranopia));
    vision.set_mode(Some(ColorVisionMode::Simulate));
    vision.set_strength(Some(1.0)).expect("a strength from 0 to 1");
}

/// A 2D app with the shared filter shaders and the stage's options, its one
/// camera clearing all of a 64x64 window of `format` to `background` and
/// seeing nothing else.
fn stage_app(gpu: &GpuDevice, format: TextureFormat, background: acacia_core::Color) -> (App, GpuTextureId) {
    let registries: Vec<_> = RENDER2D_REGISTRIES
        .iter()
        .copied()
        .chain([("acacia-render", acacia_render::shader_registry::VARIANT_SETS)])
        .collect();
    let mut app = render2d_app(gpu, &registries, acacia_render::AcaciaRenderer::new());
    spawn_white_tile(&mut app, gpu);
    app.add_resource(Graphics::default());
    app.add_resource(ColorVision::default());
    let (mut app, output) = camera_app_from(gpu, app, format);
    spawn_camera(
        &mut app,
        camera(0, [0.0, 0.0, 1.0, 1.0], CameraClearMode::SolidColor, background),
        Vec2::splat(1000.0),
    );
    (app, output)
}

fn set_brightness(app: &mut App, brightness: f32) {
    app.world
        .resource_mut::<Graphics>()
        .set_brightness(brightness)
        .expect("a brightness above zero");
}

fn read(app: &App, gpu: &GpuDevice, texture: GpuTextureId, width: u32, height: u32) -> Vec<u8> {
    let textures = app.world.resource::<TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(texture).unwrap(),
        width,
        height,
    ))
}

fn pixel_at(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let start = ((y * width + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

/// The corners and the middle of a `width` by `height` frame, each showing
/// `want`.
fn everywhere(width: u32, height: u32, want: [u8; 4]) -> [(u32, u32, [u8; 4]); 5] {
    let (right, bottom) = (width - 1, height - 1);
    [
        (0, 0, want),
        (right, 0, want),
        (0, bottom, want),
        (right, bottom, want),
        (width / 2, height / 2, want),
    ]
}

#[test]
fn a_2d_frame_without_post_is_shown_once_at_the_brightness_in_every_window() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in WINDOW_FORMATS {
        let (mut app, output) = stage_app(&gpu, format, GREY);
        let drawn = pixel_at(&render(&mut app, &gpu, output), SIZE, 32, 32);
        if format == TextureFormat::Rgba8UnormSrgb {
            assert_eq!(drawn, [119, 119, 119, 255], "{format:?}");
        }

        for brightness in [2.0, 0.5] {
            set_brightness(&mut app, brightness);
            let pixels = render(&mut app, &gpu, output);
            assert_pixels_in(&pixels, SIZE, &everywhere(SIZE, SIZE, brightened(drawn, brightness)));
        }

        set_brightness(&mut app, 1.0);
        let pixels = render(&mut app, &gpu, output);
        assert_pixels_in(&pixels, SIZE, &everywhere(SIZE, SIZE, drawn));
    }
}

#[test]
fn a_2d_frame_is_shown_through_the_color_vision_filter_in_every_window() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in WINDOW_FORMATS {
        let (mut app, output) = stage_app(&gpu, format, RED);
        let drawn = pixel_at(&render(&mut app, &gpu, output), SIZE, 32, 32);
        assert_eq!(drawn, [255, 0, 0, 255], "{format:?}");

        simulate_deuteranopia(&mut app.world);
        let pixels = render(&mut app, &gpu, output);
        let want = shown(drawn, Some(&DEUTERANOPIA), 1.0);
        assert_ne!(want, drawn);
        assert_pixels_in(&pixels, SIZE, &everywhere(SIZE, SIZE, want));

        set_brightness(&mut app, 2.0);
        let pixels = render(&mut app, &gpu, output);
        let want = shown(drawn, Some(&DEUTERANOPIA), 2.0);
        assert_pixels_in(&pixels, SIZE, &everywhere(SIZE, SIZE, want));
    }
}

#[test]
fn a_render_texture_and_an_editor_viewport_are_drawn_as_they_are() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, output) = stage_app(&gpu, TextureFormat::Rgba8UnormSrgb, GREY);
    let mut targets = RuntimeRenderTextureRegistry::new();
    let target = targets
        .create_with_gpu(
            32,
            32,
            GpuTextureFormat::Rgba8UnormSrgb,
            &gpu,
            &mut app.world.resource_mut::<TextureStore>(),
        )
        .expect("a render texture");
    app.world.insert_resource(targets);
    spawn_camera(
        &mut app,
        camera(1, [0.0, 0.0, 1.0, 1.0], CameraClearMode::SolidColor, GREY)
            .with_target_texture(acacia_core::engine::texture_ref_from_parts(
                acacia_core::engine::TextureRefParts::RuntimeRenderTexture(target.value()),
            ))
            .unwrap(),
        Vec2::splat(1000.0),
    );
    set_brightness(&mut app, 2.0);

    let window = render(&mut app, &gpu, output);

    let drawn = [119, 119, 119, 255];
    assert_pixels_in(&window, SIZE, &everywhere(SIZE, SIZE, brightened(drawn, 2.0)));
    let texture = app
        .world
        .resource::<RuntimeRenderTextureRegistry>()
        .get(target)
        .and_then(|target| acacia_gpu::engine::RuntimeRenderTextureState::of(target).color_texture)
        .expect("the render texture's colour target");
    assert_pixels_in(&read(&app, &gpu, texture, 32, 32), 32, &everywhere(32, 32, drawn));

    app.world.insert_resource(FrameTarget::imported(
        FrameTargetKind::EditorViewport,
        output,
        SIZE,
        SIZE,
        TextureFormat::Rgba8UnormSrgb,
    ));
    let viewport = render(&mut app, &gpu, output);
    assert_pixels_in(&viewport, SIZE, &everywhere(SIZE, SIZE, drawn));
}

#[test]
fn a_resized_window_is_shown_whole_at_its_new_size() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, output) = stage_app(&gpu, TextureFormat::Rgba8UnormSrgb, GREY);
    set_brightness(&mut app, 2.0);
    let want = brightened([119, 119, 119, 255], 2.0);
    let pixels = render(&mut app, &gpu, output);
    assert_pixels_in(&pixels, SIZE, &everywhere(SIZE, SIZE, want));

    for (width, height) in [(40, 24), (96, 80)] {
        let resized = FrameTargetDescriptor::new(
            FrameTargetKind::Swapchain,
            "output_stage_resized",
            width,
            height,
            TextureFormat::Rgba8UnormSrgb,
        )
        .with_debug_readback()
        .create(&gpu, &mut app.world.resource_mut::<TextureStore>());
        let texture = resized.texture;
        app.world.insert_resource(resized);
        app.run_frame(FrameExecution::RenderOnly);
        let pixels = read(&app, &gpu, texture, width, height);
        assert_pixels_in(&pixels, width, &everywhere(width, height, want));
    }
}

#[test]
fn a_screen_capture_shows_the_frame_the_window_shows() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, output) = stage_app(&gpu, TextureFormat::Rgba8UnormSrgb, RED);
    simulate_deuteranopia(&mut app.world);
    set_brightness(&mut app, 2.0);
    let mut readbacks = ReadbackRegistry::new();
    let mut requests = ScreenCaptureRequests::default();
    let handle = requests.request(&mut readbacks);
    app.world.insert_resource(readbacks);
    app.world.insert_resource(requests);

    let window = render(&mut app, &gpu, output);

    let deadline = Instant::now() + Duration::from_secs(20);
    let status = loop {
        let status = app
            .world
            .resource_mut::<ReadbackRegistry>()
            .poll(handle, Some(&gpu))
            .unwrap();
        if status != ReadbackStatus::Pending || Instant::now() >= deadline {
            break status;
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    assert_eq!(status, ReadbackStatus::Done);
    let readbacks = app.world.resource::<ReadbackRegistry>();
    let want = shown([255, 0, 0, 255], Some(&DEUTERANOPIA), 2.0);
    assert_pixels_in(&window, SIZE, &everywhere(SIZE, SIZE, want));
    assert_eq!(readbacks.get_data(handle).unwrap(), window.as_slice());
}
