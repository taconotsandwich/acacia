use std::f32::consts::{FRAC_PI_3, PI};
use std::sync::Arc;

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_core::AssetId;
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_ecs::{Entity, GlobalTransform3D, RenderLayers};
use acacia_gpu::{GpuDevice, TextureStore, TextureUsages};
use acacia_material::{Material, MaterialStore, UnlitMaterial};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::{
    CameraClearMode, FrameTarget, FrameTargetDescriptor, RenderPipeline, RenderTargetSettings,
    ScreenSize,
};
use acacia_render2d::{
    Camera2D, InterleavedCamera2DPlugin, PixelsPerUnit, Rect2, RenderPlugin2D, Sprite,
    SpritePlugin, SpriteRenderer,
};
use acacia_render3d::{Camera3D, MaterialId, MeshFilter3D, MeshRenderer3D, Projection};
use acacia_shader::{ShaderVariantCache, ShaderVariantSet};
use acacia_shader_aot::build_shader_library;
use acacia_tilemap::TilemapRenderPlugin;
use glam::{Quat, Vec2, Vec3};

mod camera_effects;
mod decals;
mod depth_precision;
mod emissive;
pub(super) mod jitter;
mod lighting;
mod multisampling;
mod output_preparation;
mod vfx_depth;
mod viewports;
use multisampling::check_same_under_4x;
mod rendering_path;
mod target_settings;
pub(super) mod terrain;
mod zones;

use emissive::glowing_blue;

use super::render2d_frame::{
    loaded, shader_backend, spawn_white_tile, white_atlas, RENDER2D_REGISTRIES, SIZE,
};

pub(super) const TEAL: [f32; 4] = [0.0, 128.0 / 255.0, 1.0, 1.0];
pub(super) const FULL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const WHITE: Pixel = Pixel::Is([255; 4]);
pub(super) const TEAL_PIXEL: Pixel = Pixel::Is([0, 128, 255, 255]);

/// A mixed 2D and 3D app drawing into a 64x64 game view, with a Camera3D
/// clearing red and no Camera2D. A lit app has 2D lighting and a white sprite;
/// an unlit one has the white tile of the 2D fixtures.
pub(super) fn mixed_app(gpu: &GpuDevice, lit: bool) -> (App, FrameTarget) {
    let (mut app, target, _) = bare_mixed_app(gpu, lit);
    if lit {
        spawn_white_sprite(&mut app, gpu);
    } else {
        spawn_white_tile(&mut app, gpu);
    }
    (app, target)
}

/// The app [`mixed_app`] builds, without its 2D content, and its Camera3D.
fn bare_mixed_app(gpu: &GpuDevice, lit: bool) -> (App, FrameTarget, Entity) {
    bare_mixed_app_with(gpu, lit, &[])
}

/// [`bare_mixed_app`], also compiling the shaders of `registries`.
pub(super) fn bare_mixed_app_with(
    gpu: &GpuDevice,
    lit: bool,
    registries: &[(&'static str, &'static [ShaderVariantSet])],
) -> (App, FrameTarget, Entity) {
    composed_mixed_app(gpu, lit, registries, true, 1)
}

/// [`bare_mixed_app_with`], rendering each `Camera2D` as its own job only
/// with `camera2d_jobs`, and drawing at `sample_count` samples per pixel.
pub(super) fn composed_mixed_app(
    gpu: &GpuDevice,
    lit: bool,
    registries: &[(&'static str, &'static [ShaderVariantSet])],
    camera2d_jobs: bool,
    sample_count: u32,
) -> (App, FrameTarget, Entity) {
    let registries = [
        (
            "acacia-material",
            acacia_material::shader_registry::SHADER_VARIANT_SETS,
        ),
        (
            "acacia-light3d",
            acacia_light3d::shader_registry::VARIANT_SETS,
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
        (
            "acacia-post/post3d",
            acacia_post::shader_registry::POST3D_VARIANT_SETS,
        ),
        ("acacia-line", acacia_line::shader_registry::VARIANT_SETS),
    ]
    .into_iter()
    .chain(RENDER2D_REGISTRIES.iter().copied())
    .chain(lit.then_some((
        "acacia-light2d",
        acacia_light2d::shader_registry::VARIANT_SETS,
    )))
    .chain(registries.iter().copied())
    .collect::<Vec<_>>();
    let shaders = Arc::new(build_shader_library(&registries, &[shader_backend(gpu)]).unwrap());
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_resource(ShaderVariantCache::new(shaders));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(acacia_render3d::RenderPlugin3D);
    // After the render core inserts the default settings, before the plugins
    // that build their pipelines at the sample count they name.
    app.add_resource(RenderTargetSettings {
        sample_count,
        ..Default::default()
    });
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
    // Pixel fixtures choose unjittered rendering. Temporal tests opt in to
    // one resolve explicitly; the real default is covered by host captures.
    assert!(app
        .world
        .resource_mut::<RenderPipeline>()
        .remove_feature("acacia::temporal_aa"));
    if camera2d_jobs {
        app.add_plugin(InterleavedCamera2DPlugin);
    }
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
        .with_debug_readback()
        .with_usage(TextureUsages::COPY_DST)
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
    (app, target, camera3d)
}

/// Spawn one white 64x64 sprite covering world [-32, 32] on both axes.
fn spawn_white_sprite(app: &mut App, gpu: &GpuDevice) -> Entity {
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
    entity
}

/// Render one frame and read the game view back.
pub(super) fn render(app: &mut App, target: &FrameTarget, gpu: &GpuDevice) -> Vec<u8> {
    app.run_frame(FrameExecution::UpdateAndRender);
    read_frame(app, target, gpu)
}

pub(super) fn read_frame(app: &App, target: &FrameTarget, gpu: &GpuDevice) -> Vec<u8> {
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
pub(super) fn pixel(pixels: &[u8], x: u32) -> [u8; 4] {
    let start = ((32 * SIZE + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Pixel {
    /// The 3D clear goes through tone mapping, so red stays only mostly red.
    Reddish,
    /// So does a blue 3D mesh.
    Bluish,
    /// And anything drawn green before the 3D image is anti-aliased.
    Greenish,
    /// A white sprite a Camera3D sees: tone mapping takes it below 255, to an
    /// opaque light grey.
    ToneMappedWhite,
    Is([u8; 4]),
}

impl Pixel {
    pub(super) fn matches(self, got: [u8; 4]) -> bool {
        // An opaque pixel whose `main` channel is bright and well above the
        // other colors.
        let mostly = |main: usize| {
            got[3] == 255
                && got[main] >= 96
                && (0..3)
                    .filter(|&other| other != main)
                    .all(|other| u16::from(got[main]) >= u16::from(got[other]) + 64)
        };
        match self {
            Pixel::Reddish => mostly(0),
            Pixel::Bluish => mostly(2),
            Pixel::Greenish => mostly(1),
            Pixel::ToneMappedWhite => {
                got[3] == 255
                    && (192..=250).contains(&got[0])
                    && got[..3].iter().all(|channel| channel.abs_diff(got[0]) <= 1)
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
            (
                CameraClearMode::DontClear,
                [0.5, 0.0, 0.5, 1.0],
                64.0,
                red,
                red,
            ),
            (CameraClearMode::SolidColor, FULL, 32.0, WHITE, TEAL_PIXEL),
            (
                CameraClearMode::SolidColor,
                [0.5, 0.0, 0.5, 1.0],
                64.0,
                red,
                TEAL_PIXEL,
            ),
        ],
    );
}

#[test]
fn a_camera2d_with_no_job_of_its_own_draws_its_layer_over_the_camera3d() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, _) = composed_mixed_app(&gpu, false, &[], false, 1);
    spawn_white_tile(&mut app, &gpu);
    let camera2d = app.world.spawn();
    app.world.add_component(
        camera2d,
        Camera2D {
            priority: 1,
            clear_mode: CameraClearMode::DontClear as u8,
            ..Default::default()
        },
    );
    app.world.add_component(
        camera2d,
        GlobalTransform2D {
            position: Vec2::new(32.0, 0.0),
            ..Default::default()
        },
    );
    let pixels = render(&mut app, &target, &gpu);
    // Sees world x in [0, 64]: the tile covers the left half.
    let got = [16, 48].map(|x| pixel(&pixels, x));
    assert!(
        WHITE.matches(got[0]) && Pixel::Reddish.matches(got[1]),
        "got {got:?}, want the tile on the left over the Camera3D's red"
    );
}

/// What a test adds to a [`world_space_app`]: the shaders of `registries`,
/// and `setup`, run on the app before its first frame.
#[derive(Clone, Copy)]
pub(super) struct Extra {
    pub(super) registries: &'static [(&'static str, &'static [ShaderVariantSet])],
    pub(super) setup: fn(&mut App),
}

/// An [`Extra`] adding nothing.
const NO_EXTRA: Extra = Extra {
    registries: &[],
    setup: |_| {},
};

/// A mixed app drawing at `sample_count` samples per pixel, whose Camera3D
/// looks at the white sprite, put on layer 1, from z = 111, so its 60 degree
/// view spans world [-64, 64] at z = 0, two world units to a pixel. A blue
/// box at z = 10, drawn in `box_material`, hides the sprite's left half. The
/// app also has what `extra` adds. Returns the app, its game view, its
/// Camera3D and the sprite.
pub(super) fn world_space_app(
    gpu: &GpuDevice,
    sample_count: u32,
    box_material: impl Material,
    extra: Extra,
) -> (App, FrameTarget, Entity, Entity) {
    let (mut app, target, camera3d) =
        composed_mixed_app(gpu, false, extra.registries, true, sample_count);
    app.world.register_component::<RenderLayers>("RenderLayers");
    let sprite = spawn_white_sprite(&mut app, gpu);
    app.world.add_component(sprite, RenderLayers(0b10));
    look_at_z0_from_z111(&mut app, camera3d);
    let material = MaterialId(AssetId::new());
    app.world
        .resource_mut::<MaterialStore>()
        .insert(material, box_material);
    app.world.register_component::<MeshFilter3D>("MeshFilter3D");
    app.world
        .register_component::<MeshRenderer3D>("MeshRenderer3D");
    let blue_box = app.world.spawn();
    app.world.add_component(
        blue_box,
        MeshFilter3D {
            mesh: loaded(cube_mesh()),
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        blue_box,
        MeshRenderer3D {
            material,
            ..Default::default()
        },
    );
    app.world.add_component(
        blue_box,
        GlobalTransform3D {
            position: Vec3::new(-16.0, 0.0, 10.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::new(32.0, 32.0, 1.0),
        },
    );
    (extra.setup)(&mut app);
    (app, target, camera3d, sprite)
}

/// The blue the forward path draws the box of [`world_space_app`] in.
fn unlit_blue() -> UnlitMaterial {
    UnlitMaterial {
        base_color: [0.0, 0.0, 1.0, 1.0],
        ..Default::default()
    }
}

/// Put `camera3d` at z = 111 with a 60 degree view, which spans world
/// [-64, 64] at z = 0, two world units to a pixel.
pub(super) fn look_at_z0_from_z111(app: &mut App, camera3d: Entity) {
    app.world
        .get_component_mut::<Camera3D>(camera3d)
        .unwrap()
        .projection = Projection::Perspective {
        fov_y: FRAC_PI_3,
        aspect: 1.0,
        near: 0.1,
        far: 1000.0,
    };
    *app.world
        .get_component_mut::<GlobalTransform3D>(camera3d)
        .unwrap() = GlobalTransform3D {
        position: Vec3::new(0.0, 0.0, 111.0),
        rotation: Quat::from_rotation_y(PI),
        scale: Vec3::ONE,
    };
}

#[test]
fn a_camera3d_draws_the_sprites_it_sees_in_world_space_behind_nearer_meshes() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera3d, _) = world_space_app(&gpu, 1, unlit_blue(), NO_EXTRA);
    let check = |app: &mut App, case: &str, want: [Pixel; 3]| {
        let pixels = render(app, &target, &gpu);
        // Left of the sprite, the box in front of it, then the sprite.
        let got = [8, 24, 40].map(|x| pixel(&pixels, x));
        assert!(
            want.iter().zip(got).all(|(want, got)| want.matches(got)),
            "{case}: got {got:?}, want {want:?}"
        );
    };
    // The sprite draws among the meshes, so the tone map treats its white as
    // it treats the box's blue and the clear's red.
    check(
        &mut app,
        "a Camera3D seeing layer 1",
        [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite],
    );
    app.world
        .get_component_mut::<Camera3D>(camera3d)
        .unwrap()
        .culling_mask = 0b01;
    check(
        &mut app,
        "a Camera3D not seeing layer 1",
        [Pixel::Reddish, Pixel::Bluish, Pixel::Reddish],
    );
    app.world
        .get_component_mut::<Camera3D>(camera3d)
        .unwrap()
        .culling_mask = u32::MAX;
    // A Camera2D looking at nothing changes neither what the Camera3D draws
    // nor, since it does not clear, the image.
    let camera2d = app.world.spawn();
    app.world.add_component(
        camera2d,
        Camera2D {
            priority: 1,
            clear_mode: CameraClearMode::DontClear as u8,
            ..Default::default()
        },
    );
    app.world.add_component(
        camera2d,
        GlobalTransform2D {
            position: Vec2::new(1000.0, 0.0),
            ..Default::default()
        },
    );
    check(
        &mut app,
        "a Camera3D under a Camera2D looking elsewhere",
        [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite],
    );
}

#[test]
fn a_camera3d_tone_maps_its_sprites_as_it_tone_maps_meshes_of_their_colour() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // The sprite's sRGB tint decodes to the box's linear grey.
    let grey = 128.0 / 255.0;
    let linear_grey = 0.215_861;
    let box_material = UnlitMaterial {
        base_color: [linear_grey, linear_grey, linear_grey, 1.0],
        ..Default::default()
    };
    let (mut app, target, _, sprite) = world_space_app(&gpu, 1, box_material, NO_EXTRA);
    app.world
        .get_component_mut::<SpriteRenderer>(sprite)
        .unwrap()
        .color = [grey, grey, grey, 1.0];
    let pixels = render(&mut app, &target, &gpu);
    let (on_box, on_sprite) = (pixel(&pixels, 24), pixel(&pixels, 40));
    assert!(
        on_box
            .iter()
            .zip(on_sprite)
            .all(|(a, b)| a.abs_diff(b) <= 1),
        "got {on_sprite:?} on the sprite, {on_box:?} on the box"
    );
}

/// The pixels left of the box, on it and on the sprite that the Camera3D of
/// [`world_space_app`] renders at `samples` per pixel, with the box drawn in
/// `box_material`, the features `disabled` turned off and what `extra` adds.
fn world_space_pixels<M: Material + Clone>(
    gpu: &GpuDevice,
    samples: u32,
    box_material: &M,
    disabled: &[&str],
    extra: Extra,
) -> [[u8; 4]; 3] {
    let (mut app, target, _, _) = world_space_app(gpu, samples, box_material.clone(), extra);
    let pipeline = app.world.resource_mut::<RenderPipeline>();
    for &id in disabled {
        pipeline.set_feature_enabled(id, false);
    }
    fill_green(&app, &target, gpu);
    let pixels = render(&mut app, &target, gpu);
    [8, 24, 40].map(|x| pixel(&pixels, x))
}

/// Fill `target` with green, which no world-space test draws, so a frame
/// the GPU rejects reads back green instead of what the target's memory
/// held last, which can be an earlier frame of the same scene.
fn fill_green(app: &App, target: &FrameTarget, gpu: &GpuDevice) {
    let textures = app.world.resource::<TextureStore>();
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: textures.texture(target.texture).unwrap(),
            mip_level: 0,
            origin: acacia_gpu::api::Origin3d::default(),
            aspect: acacia_gpu::api::TextureAspect::All,
        },
        &[0, 255, 0, 255].repeat((SIZE * SIZE) as usize),
        acacia_gpu::api::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(SIZE * 4),
            rows_per_image: Some(SIZE),
        },
        acacia_gpu::api::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
}

#[test]
fn a_forward_camera3d_renders_the_same_under_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // The forward path, unshadowed: no deferred features, nor the shadow
    // atlas. The box hides the sprite's left half in every sample.
    let disabled = [
        "acacia::gbuffer",
        "acacia::deferred_lighting",
        "acacia::shadow_csm",
    ];
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite];
    check_same_under_4x(&gpu, &unlit_blue(), &disabled, NO_EXTRA, want);
}

#[test]
fn a_deferred_camera3d_renders_the_same_under_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // A box the gbuffer pass draws and the deferred lighting pass shades, in
    // front of the sprite.
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite];
    check_same_under_4x(&gpu, &glowing_blue(), &[], NO_EXTRA, want);
}
