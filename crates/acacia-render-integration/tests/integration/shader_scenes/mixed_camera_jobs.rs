use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{AssetId, Quaternion, Rect, Vector2, Vector3};
use std::f32::consts::{FRAC_PI_3, PI};

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::{Entity, RenderLayers, WorldTransform3D};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_material::{Material, MaterialStore, UnlitMaterial};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::{
    AcaciaRenderer, CameraClearMode, FrameTarget, FrameTargetDescriptor, RenderTargetSettings, RenderingPath,
    ScreenSize,
};
use acacia_render2d::{
    Camera2D, InterleavedCamera2DPlugin, PixelsPerUnit, RenderPlugin2D, SpritePlugin, SpriteRenderer,
};
use acacia_render3d::{Camera3D, CameraLens, MaterialId, MeshFilter, MeshRenderer, ProjectionType};
use acacia_rhi::TextureUsages;
use acacia_shader::{ShaderVariantCache, ShaderVariantSet};
use acacia_tilemap::TilemapRenderPlugin2D;
use glam::{Quat, Vec2};

mod authored_surface;
mod camera_effects;
mod decals;
mod depth_precision;
mod emissive;
mod gizmos2d;
pub(super) mod jitter;
#[cfg(feature = "acacia-lighting2d")]
mod lighting;
#[cfg(feature = "acacia-tweening")]
mod material_colors;
mod multisampling;
mod output_preparation;
mod pixels;
mod project_lighting;
mod project_material;
#[cfg(feature = "acacia-particles3d")]
mod vfx_depth;
mod viewports;
use multisampling::check_same_under_4x;
mod rendering_path;
#[cfg(feature = "test-shader-graphs")]
mod shader_graph;
mod surface_lighting;
mod target_settings;
#[cfg(feature = "acacia-terrain3d")]
pub(super) mod terrain;
mod window_main_camera;
mod world_sprites;
mod zones;

use emissive::glowing_blue;
pub(super) use pixels::Pixel;

use acacia_shader_test_support::{SIZE, loaded, shader_backend};

use super::render2d_frame::{RENDER2D_REGISTRIES, spawn_white_tile, white_atlas};

pub(super) const TEAL: acacia_core::Color = acacia_core::Color::new(0.0, 128.0 / 255.0, 1.0, 1.0);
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
    #[cfg(feature = "acacia-lighting2d")]
    let light2d = lit.then_some(("acacia-light2d", acacia_light2d::shader_registry::VARIANT_SETS));
    #[cfg(not(feature = "acacia-lighting2d"))]
    let light2d: Option<(&str, &[ShaderVariantSet])> = {
        assert!(!lit, "lit mixed-camera scenes require acacia-lighting2d");
        None
    };
    let registries = [
        ("acacia-material", acacia_material::shader_registry::SHADER_VARIANT_SETS),
        ("acacia-light3d", acacia_light3d::shader_registry::VARIANT_SETS),
        ("acacia-render3d", acacia_render3d::shader_registry::VARIANT_SETS),
        ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ("acacia-post", acacia_post::shader_registry::SHARED_VARIANT_SETS),
        ("acacia-post/post3d", acacia_post::shader_registry::POST3D_VARIANT_SETS),
        ("acacia-line", acacia_line::shader_registry::VARIANT_SETS),
    ]
    .into_iter()
    .chain(RENDER2D_REGISTRIES.iter().copied())
    .chain(light2d)
    .chain(registries.iter().copied())
    .collect::<Vec<_>>();
    let registry = super::shader_registry(registries);
    let shaders = acacia_shader_test_support::shared_library(&registry, shader_backend(gpu));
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
    app.add_resource(ScreenSize::new(SIZE, SIZE));
    app.add_resource(PixelsPerUnit::new(1.0));
    app.add_plugin(SpritePlugin);
    #[cfg(feature = "acacia-lighting2d")]
    if lit {
        app.add_plugin(acacia_light2d::LightPlugin2D);
    }
    app.add_plugin(RenderPlugin2D);
    app.add_plugin(TilemapRenderPlugin2D);
    // Pixel fixtures choose unjittered rendering. Temporal tests opt in to
    // one resolve explicitly; the real default is covered by host captures.
    assert!(
        app.world
            .resource_mut::<AcaciaRenderer>()
            .remove_feature("acacia::temporal_anti_aliasing")
    );
    if camera2d_jobs {
        app.add_plugin(InterleavedCamera2DPlugin);
    }
    acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
        .with_debug_readback()
        .with_usage(TextureUsages::COPY_DST)
        .create(gpu, &mut app.world.resource_mut::<TextureStore>());
    app.add_resource(target.clone());
    let camera3d = app.world.spawn();
    app.world.add_component(
        camera3d,
        Camera3D::default()
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(acacia_core::Color::new(1.0, 0.0, 0.0, 1.0)),
    );
    app.world.add_component(camera3d, WorldTransform3D::default());
    (app, target, camera3d)
}

/// Spawn one white 64x64 sprite covering world [-32, 32] on both axes.
fn spawn_white_sprite(app: &mut App, gpu: &GpuDevice) -> Entity {
    let atlas = white_atlas(app, gpu);
    let sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(SIZE as f32)),
        Vec2::splat(0.5),
        1.0,
    ));
    let entity = app.world.spawn();
    app.world
        .add_component(entity, acacia_render2d::engine::sprite_renderer_from_handle(sprite));
    app.world.add_component(entity, WorldTransform2D::default());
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

/// For each case, draw a Camera2D of priority 1 over the Camera3D, then check
/// the pixels left and right of the middle.
fn check_camera2d_cases(gpu: &GpuDevice, lit: bool, cases: &[(CameraClearMode, [f32; 4], f32, Pixel, Pixel)]) {
    let (mut app, target) = mixed_app(gpu, lit);
    let camera2d = app.world.spawn();
    app.world.add_component(camera2d, Camera2D::default());
    app.world.add_component(camera2d, WorldTransform2D::default());
    for &(mode, viewport, x, left, right) in cases {
        *app.world.get_component_mut::<Camera2D>(camera2d).unwrap() = Camera2D::default()
            .with_priority(1)
            .with_viewport(acacia_render::CameraViewport {
                x: viewport[0],
                y: viewport[1],
                width: viewport[2],
                height: viewport[3],
            })
            .expect("valid viewport")
            .with_clear_mode(mode)
            .with_clear_color(TEAL);
        let mut wt = app.world.get_component_mut::<WorldTransform2D>(camera2d).unwrap();
        *wt = acacia_ecs::engine::world_transform_2d(Vec2::new(x, 0.0), wt.rotation(), wt.scale().to_glam());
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
            (CameraClearMode::DontClear, FULL, 32.0, WHITE, Pixel::Reddish),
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

#[cfg(feature = "acacia-lighting2d")]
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
            (CameraClearMode::DontClear, [0.5, 0.0, 0.5, 1.0], 64.0, red, red),
            (CameraClearMode::SolidColor, FULL, 32.0, WHITE, TEAL_PIXEL),
            (CameraClearMode::SolidColor, [0.5, 0.0, 0.5, 1.0], 64.0, red, TEAL_PIXEL),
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
        Camera2D::default()
            .with_priority(1)
            .with_clear_mode(CameraClearMode::DontClear),
    );
    app.world.add_component(
        camera2d,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(32.0, 0.0))
            .to_world(),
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
    let (mut app, target, camera3d) = composed_mixed_app(gpu, false, extra.registries, true, sample_count);
    app.world.register_component::<RenderLayers>("RenderLayers");
    let sprite = spawn_white_sprite(&mut app, gpu);
    app.world.add_component(sprite, RenderLayers(0b10));
    look_at_z0_from_z111(&mut app, camera3d);
    let material = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(material, box_material);
    app.world.register_component::<MeshFilter>("MeshFilter");
    app.world.register_component::<MeshRenderer>("MeshRenderer");
    let blue_box = app.world.spawn();
    app.world.add_component(
        blue_box,
        acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
    );
    app.world
        .add_component(blue_box, MeshRenderer::default().with_material(material.into()));
    app.world.add_component(
        blue_box,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(-16.0, 0.0, 10.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::new(32.0, 32.0, 1.0))
            .to_world(),
    );
    (extra.setup)(&mut app);
    (app, target, camera3d, sprite)
}

/// The blue the forward path draws the box of [`world_space_app`] in.
fn unlit_blue() -> UnlitMaterial {
    UnlitMaterial::default().with_base_color(acacia_core::Color::new(0.0, 0.0, 1.0, 1.0))
}

/// Put `camera3d` at z = 111 with a 60 degree view, which spans world
/// [-64, 64] at z = 0, two world units to a pixel.
pub(super) fn look_at_z0_from_z111(app: &mut App, camera3d: Entity) {
    let mut view = app.world.get_component_mut::<Camera3D>(camera3d).unwrap();
    view.set_projection_type(ProjectionType::Perspective);
    view.set_aspect(1.0).unwrap();
    let lens = view.lens();
    view.set_lens(
        lens.with_field_of_view(FRAC_PI_3)
            .with_near_clip(0.1)
            .with_far_clip(1000.0),
    )
    .unwrap();
    *app.world.get_component_mut::<WorldTransform3D>(camera3d).unwrap() = acacia_ecs::Transform3D::identity()
        .with_local_position(Vector3::new(0.0, 0.0, 111.0))
        .with_local_rotation(Quat::from_rotation_y(PI).to_script())
        .with_local_scale(Vector3::ONE)
        .to_world();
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
        .set_culling_mask(acacia_app::RenderLayerMask::new(0b01));
    check(
        &mut app,
        "a Camera3D not seeing layer 1",
        [Pixel::Reddish, Pixel::Bluish, Pixel::Reddish],
    );
    app.world
        .get_component_mut::<Camera3D>(camera3d)
        .unwrap()
        .set_culling_mask(acacia_app::RenderLayerMask::ALL);
    // A Camera2D looking at nothing changes neither what the Camera3D draws
    // nor, since it does not clear, the image.
    let camera2d = app.world.spawn();
    app.world.add_component(
        camera2d,
        Camera2D::default()
            .with_priority(1)
            .with_clear_mode(CameraClearMode::DontClear),
    );
    app.world.add_component(
        camera2d,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(1000.0, 0.0))
            .to_world(),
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
    let grey = acacia_core::Color::new(0.5, 0.5, 0.5, 1.0);
    let box_material = UnlitMaterial::default().with_base_color(grey);
    let (mut app, target, _, sprite) = world_space_app(&gpu, 1, box_material, NO_EXTRA);
    app.world
        .get_component_mut::<SpriteRenderer>(sprite)
        .unwrap()
        .set_color(grey);
    let pixels = render(&mut app, &target, &gpu);
    let (on_box, on_sprite) = (pixel(&pixels, 24), pixel(&pixels, 40));
    assert!(
        on_box.iter().zip(on_sprite).all(|(a, b)| a.abs_diff(b) <= 1),
        "got {on_sprite:?} on the sprite, {on_box:?} on the box"
    );
}

/// The pixels left of the box, on it and on the sprite that the Camera3D of
/// [`world_space_app`] renders at `samples` per pixel, with the box drawn in
/// `box_material`, the pipeline shaped for `path`, the features `disabled`
/// turned off and what `extra` adds.
fn world_space_pixels<M: Material + Clone>(
    gpu: &GpuDevice,
    samples: u32,
    box_material: &M,
    path: Option<RenderingPath>,
    disabled: &[&str],
    extra: Extra,
) -> [[u8; 4]; 3] {
    let (mut app, target, _, _) = world_space_app(gpu, samples, box_material.clone(), extra);
    let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
    if let Some(path) = path {
        pipeline.shape_for(Some(path));
    }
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
            origin: acacia_rhi::Origin3d::default(),
            aspect: acacia_rhi::TextureAspect::All,
        },
        &[0, 255, 0, 255].repeat((SIZE * SIZE) as usize),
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
}

#[test]
fn a_forward_camera3d_renders_the_same_under_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // The forward path: the box hides the sprite's left half in every sample.
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite];
    check_same_under_4x(&gpu, &unlit_blue(), Some(RenderingPath::Forward), &[], NO_EXTRA, want);
}

#[test]
fn a_deferred_camera3d_renders_the_same_under_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // A box the gbuffer pass draws and the deferred lighting pass shades, in
    // front of the sprite.
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite];
    check_same_under_4x(&gpu, &glowing_blue(), None, &[], NO_EXTRA, want);
}
