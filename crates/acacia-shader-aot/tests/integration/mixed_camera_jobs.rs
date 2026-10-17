use std::sync::Arc;

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_render::{CameraClearMode, FrameTarget, FrameTargetDescriptor, ScreenSize};
use acacia_render2d::{
    Camera2D, InterleavedCamera2DPlugin, PixelsPerUnit, Rect2, RenderPlugin2D, Sprite,
    SpritePlugin, SpriteRenderer,
};
use acacia_render3d::Camera3D;
use acacia_shader::ShaderVariantCache;
use acacia_shader_aot::build_shader_library;
use acacia_tilemap::TilemapRenderPlugin;
use glam::Vec2;

use super::render2d_frame::{
    loaded, shader_backend, spawn_white_tile, white_atlas, RENDER2D_REGISTRIES, SIZE,
};

const TEAL: [f32; 4] = [0.0, 0.5, 1.0, 1.0];
const FULL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const WHITE: Pixel = Pixel::Is([255; 4]);
const TEAL_PIXEL: Pixel = Pixel::Is([0, 128, 255, 255]);

/// A mixed 2D and 3D app drawing into a 64x64 game view, with a Camera3D
/// clearing red and no Camera2D. A lit app has 2D lighting and a white sprite;
/// an unlit one has the white tile of the 2D fixtures.
fn mixed_app(gpu: &GpuDevice, lit: bool) -> (App, FrameTarget) {
    let registries = [
        (
            "acacia-material",
            acacia_material::shader_registry::SHADER_VARIANT_SETS,
        ),
        (
            "acacia-render3d",
            acacia_render3d::shader_registry::VARIANT_SETS,
        ),
        (
            "acacia-render",
            acacia_render::shader_registry::VARIANT_SETS,
        ),
        (
            "acacia-post",
            acacia_post::shader_registry::SHARED_VARIANT_SETS,
        ),
        ("acacia-line", acacia_line::shader_registry::VARIANT_SETS),
    ]
    .into_iter()
    .chain(RENDER2D_REGISTRIES.iter().copied())
    .chain(lit.then_some((
        "acacia-light2d",
        acacia_light2d::shader_registry::VARIANT_SETS,
    )))
    .collect::<Vec<_>>();
    let shaders = Arc::new(build_shader_library(&registries, &[shader_backend(gpu)]).unwrap());
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_resource(ShaderVariantCache::new(shaders));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(acacia_render3d::RenderPlugin3D);
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    app.add_plugin(acacia_material::UnlitPlugin);
    app.add_plugin(acacia_material::LitPlugin);
    app.add_plugin(acacia_material::PbrPlugin);
    app.add_plugin(acacia_line::LinePlugin);
    app.add_resource(ScreenSize {
        width: SIZE,
        height: SIZE,
    });
    app.add_resource(PixelsPerUnit(1.0));
    app.add_plugin(SpritePlugin);
    if lit {
        app.add_plugin(acacia_light2d::LightPlugin2D);
    }
    app.add_plugin(RenderPlugin2D);
    app.add_plugin(TilemapRenderPlugin);
    app.add_plugin(InterleavedCamera2DPlugin);
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    if lit {
        spawn_white_sprite(&mut app, gpu);
    } else {
        spawn_white_tile(&mut app, gpu);
    }
    let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
        .with_debug_readback()
        .create(gpu, app.world.resource_mut::<TextureStore>());
    app.add_resource(target.clone());
    let camera3d = app.world.spawn();
    app.world.add_component(
        camera3d,
        Camera3D {
            clear_mode: CameraClearMode::SolidColor,
            clear_color: [1.0, 0.0, 0.0, 1.0],
            ..Default::default()
        },
    );
    app.world
        .add_component(camera3d, GlobalTransform3D::default());
    (app, target)
}

/// Spawn one white 64x64 sprite covering world [-32, 32] on both axes.
fn spawn_white_sprite(app: &mut App, gpu: &GpuDevice) {
    let atlas = white_atlas(app, gpu);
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
}

/// Render one frame and read the game view back.
fn render(app: &mut App, target: &FrameTarget, gpu: &GpuDevice) -> Vec<u8> {
    app.run_frame(FrameExecution::UpdateAndRender);
    let textures = app.world.resource::<TextureStore>();
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(target.texture).unwrap(),
        SIZE,
        SIZE,
    ));
    drop(textures);
    pixels
}

/// The pixel at `x` on the middle row.
fn pixel(pixels: &[u8], x: u32) -> [u8; 4] {
    let start = ((32 * SIZE + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

#[derive(Debug, Clone, Copy)]
enum Pixel {
    /// The 3D clear goes through tone mapping, so red stays only mostly red.
    Reddish,
    Is([u8; 4]),
}

impl Pixel {
    fn matches(self, got: [u8; 4]) -> bool {
        match self {
            Pixel::Reddish => {
                got[3] == 255
                    && got[0] >= 96
                    && (1..3).all(|other| u16::from(got[0]) >= u16::from(got[other]) + 64)
            }
            Pixel::Is(want) => got
                .iter()
                .zip(want)
                .all(|(got, want)| got.abs_diff(want) <= 1),
        }
    }
}

/// For each case, draw a Camera2D of priority 1 over the Camera3D, then check
/// the pixels left and right of the middle.
fn check_camera2d_cases(
    gpu: &GpuDevice,
    lit: bool,
    cases: &[(CameraClearMode, [f32; 4], f32, Pixel, Pixel)],
) {
    let (mut app, target) = mixed_app(gpu, lit);
    let camera2d = app.world.spawn();
    app.world.add_component(camera2d, Camera2D::default());
    app.world
        .add_component(camera2d, GlobalTransform2D::default());
    for &(mode, viewport, x, left, right) in cases {
        *app.world.get_component_mut::<Camera2D>(camera2d).unwrap() = Camera2D {
            priority: 1,
            viewport,
            clear_mode: mode as u8,
            background_color: TEAL,
            ..Default::default()
        };
        app.world
            .get_component_mut::<GlobalTransform2D>(camera2d)
            .unwrap()
            .position = Vec2::new(x, 0.0);
        let pixels = render(&mut app, &target, gpu);
        let lighting = if lit { "lit" } else { "unlit" };
        assert!(
            left.matches(pixel(&pixels, 16)) && right.matches(pixel(&pixels, 48)),
            "{lighting} {mode:?} Camera2D in {viewport:?} at x {x}: got {:?} on the left, \
             want {left:?}; got {:?} on the right, want {right:?}",
            pixel(&pixels, 16),
            pixel(&pixels, 48)
        );
    }
}

#[test]
fn a_camera2d_draws_over_or_clears_the_camera3d_it_follows() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    check_camera2d_cases(
        &gpu,
        false,
        &[
            // Sees world x in [0, 64]: the tile covers the left half.
            (
                CameraClearMode::DontClear,
                FULL,
                32.0,
                WHITE,
                Pixel::Reddish,
            ),
            (CameraClearMode::SolidColor, FULL, 32.0, WHITE, TEAL_PIXEL),
            // Not the first camera on the window, so it clears only its own
            // viewport.
            (
                CameraClearMode::SolidColor,
                [0.5, 0.0, 0.5, 1.0],
                1000.0,
                Pixel::Reddish,
                TEAL_PIXEL,
            ),
        ],
    );
}

#[test]
fn a_lit_camera2d_draws_over_or_clears_the_camera3d_it_follows() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // The red the Camera3D draws on its own, through tone mapping.
    let (mut app, target) = mixed_app(&gpu, false);
    let red = Pixel::Is(pixel(&render(&mut app, &target, &gpu), 48));
    drop(app);
    check_camera2d_cases(
        &gpu,
        true,
        &[
            // Sees world x in [0, 64]: the sprite covers the left half.
            (CameraClearMode::DontClear, FULL, 32.0, WHITE, red),
            (CameraClearMode::SolidColor, FULL, 32.0, WHITE, TEAL_PIXEL),
        ],
    );
}
