//! The scenes the render pass benchmarks time. The integration test
//! `render_pass_scenes` loads this file too, to check that each scene draws
//! what its cases say they time.

use std::f32::consts::{FRAC_PI_3, FRAC_PI_4, PI};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use acacia_app::{App, DefaultPlugins, FrameExecution, SortLayer, SortOrder, Time};
use acacia_core::ShaderBackend;
use acacia_core::{Asset, AssetId, AssetRef, Rect, RectInt};
use acacia_ecs::{Entity, WorldTransform2D, WorldTransform3D};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_light3d::{DirectionalLight3D, RectLight, ShadowConfig, ShadowFilter};
use acacia_line::LineRenderer;
use acacia_loader::{AssetServer, Handle};
use acacia_material::{
    AdvancedRenderingConfig, AdvancedRenderingPlugin, AlphaMode, MaterialStore, PbrMaterial, UnlitMaterial,
};
use acacia_mesh::Mesh;
use acacia_mesh::primitives::cube_mesh;
use acacia_particles3d::{CpuParticleSystem3D, ParticlePlugin3D, ParticleRenderPlugin3D};
use acacia_render::camera::ExposureMode;
use acacia_render::config::{AcaciaRenderFeatureConfig, AcaciaRendererConfig, apply_authored_pipeline};
use acacia_render::{
    AcaciaRenderer, CameraClearMode, FrameTargetDescriptor, GpuProfiler, RenderTargetSettings, ScreenSize,
};
use acacia_render2d::{
    Camera2D, InterleavedCamera2DPlugin, PixelsPerUnit, RenderPlugin2D, Sprite, SpritePlugin, SpriteRenderer, YSort,
};
use acacia_render3d::{BillboardRenderer, Camera3D, CameraLens, MaterialId, MeshFilter, MeshRenderer, ProjectionType};
use acacia_rhi::{
    BufferDataLayout, Extent3d, Origin3d, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages,
};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use acacia_shader_aot::build_shader_library;
use acacia_shader_groups::CrateRegistry;
use acacia_tilemap::{TileCell2D, TileDef2D, Tilemap2D, TilemapProjection, TilemapRenderPlugin2D};
use acacia_vfx::{EmitterShapeDesc, ParticleEffect, ParticleValue, RenderMode, SimulationSpace, SortMode};
use glam::{IVec2, Quat, UVec2, Vec2, Vec3};

// The integration test loads this file by path, which would look for a plain
// `mod deform;` beside it; a path resolves the same from both.
#[cfg(all(
    feature = "acacia-rendering3d",
    any(feature = "acacia-animation3d", feature = "acacia-cloth")
))]
#[path = "render_pass_scenes/deform.rs"]
pub(crate) mod deform;
#[cfg(feature = "acacia-lighting2d")]
#[allow(
    dead_code,
    reason = "only the 2D light benchmark and the scenes' own test draw 2D lights"
)]
#[path = "render_pass_scenes/lights2d.rs"]
pub(crate) mod lights2d;
#[path = "render_pass_scenes/overrides.rs"]
pub(crate) mod overrides;

pub(crate) const WIDTH: u32 = 1920;
pub(crate) const HEIGHT: u32 = 1080;
/// The subsurface scene's scatter distance in its first color channel.
pub(crate) const SCATTER_DISTANCE: f32 = 0.0025;

/// The front of the wall the lit scenes look at.
pub(crate) const FACE: Vec3 = Vec3::new(-16.0, 0.0, 10.5);

/// The library the scenes draw with, compiled once per process.
const REGISTRIES: &[CrateRegistry] = &[
    ("acacia-material", acacia_material::shader_registry::SHADER_VARIANT_SETS),
    ("acacia-light3d", acacia_light3d::shader_registry::VARIANT_SETS),
    ("acacia-render3d", acacia_render3d::shader_registry::VARIANT_SETS),
    ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
    ("acacia-post", acacia_post::shader_registry::SHARED_VARIANT_SETS),
    ("acacia-post/post3d", acacia_post::shader_registry::POST3D_VARIANT_SETS),
    ("acacia-line", acacia_line::shader_registry::VARIANT_SETS),
    (
        "acacia-render2d",
        acacia_render2d::pipeline::shader_variants::RENDER2D_SHADER_VARIANTS,
    ),
    ("acacia-tilemap", acacia_tilemap::TILEMAP_SHADER_VARIANTS),
    ("acacia-vfx", acacia_vfx::engine::SHADER_VARIANT_SETS),
    #[cfg(feature = "acacia-lighting2d")]
    ("acacia-light2d", acacia_light2d::shader_registry::VARIANT_SETS),
    #[cfg(feature = "acacia-terrain3d")]
    ("acacia-terrain3d", acacia_terrain::TERRAIN_SHADER_VARIANTS),
    #[cfg(feature = "acacia-water")]
    ("acacia-water", acacia_water::shader_registry::variant_sets()),
];

fn shaders(gpu: &GpuDevice) -> Arc<ShaderLibrary> {
    static LIBRARY: OnceLock<Arc<ShaderLibrary>> = OnceLock::new();
    Arc::clone(LIBRARY.get_or_init(|| {
        if std::env::var_os("ACACIA_BENCH_RUN").is_some() {
            let directory = std::path::PathBuf::from(
                std::env::var_os("ACACIA_BENCH_FIXTURE").expect("prepared render-pass fixtures"),
            );
            assert_eq!(
                std::fs::read_to_string(directory.join("backend")).unwrap(),
                backend(gpu).name(),
                "prepared render backend changed"
            );
            Arc::new(ShaderLibrary::decode(&std::fs::read(directory.join("shaders.acsl")).unwrap()).unwrap())
        } else {
            Arc::new(build_shader_library(REGISTRIES, &[backend(gpu)]).unwrap())
        }
    }))
}
fn backend(gpu: &GpuDevice) -> ShaderBackend {
    match gpu.backend().id {
        acacia_rhi::BackendId::METAL => ShaderBackend::Metal,
        acacia_rhi::BackendId::WGPU => ShaderBackend::Wgpu,
        acacia_rhi::BackendId::VULKAN => ShaderBackend::Ash,
        backend => panic!("unsupported render pass scene backend: {backend:?}"),
    }
}
#[cfg_attr(
    test,
    allow(
        dead_code,
        reason = "correctness tests load shared scene helpers without benchmark preparation"
    )
)]
pub(crate) fn prepare(destination: &std::path::Path) {
    assert!(std::env::var_os("ACACIA_BENCH_RUN").is_none());
    let gpu = GpuDevice::new_with_config(&acacia_gpu_test_support::gpu_test_graphics_config())
        .expect("prepare render-pass backend");
    let library = build_shader_library(REGISTRIES, &[backend(&gpu)]).unwrap();
    std::fs::create_dir_all(destination).unwrap();
    std::fs::write(destination.join("shaders.acsl"), library.encode().unwrap()).unwrap();
    std::fs::write(destination.join("backend"), backend(&gpu).name()).unwrap();
}

pub(crate) fn loaded<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, value);
    handle
}

fn add_material(app: &mut App, material: PbrMaterial) -> MaterialId {
    let id = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(id, material);
    id
}

fn add_unlit_material(app: &mut App, material: UnlitMaterial) -> MaterialId {
    let id = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(id, material);
    id
}

fn spawn_mesh(app: &mut App, mesh: Handle<Mesh>, material: MaterialId, transform: WorldTransform3D) -> Entity {
    let entity = app.world.spawn();
    app.world
        .add_component(entity, acacia_render3d::engine::mesh_filter_from_handle(mesh));
    app.world
        .add_component(entity, MeshRenderer::default().with_material(material));
    app.world.add_component(entity, transform);
    entity
}

pub(crate) fn spawn_box(app: &mut App, material: PbrMaterial, transform: WorldTransform3D) {
    let material = add_material(app, material);
    spawn_mesh(app, loaded(cube_mesh()), material, transform);
}

/// A mixed 2D and 3D app drawing to `target` at one sample per pixel, with a
/// Camera3D, which it returns, and no lights or meshes.
pub(crate) fn base_app(gpu: &GpuDevice, target: FrameTargetDescriptor) -> (App, Entity) {
    base_app_with(gpu, target, |_| {})
}

/// [`base_app`] with the plugins `extend` adds, before the 2D renderer that
/// builds its passes from what it finds.
fn base_app_with(gpu: &GpuDevice, target: FrameTargetDescriptor, extend: impl FnOnce(&mut App)) -> (App, Entity) {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_resource(ShaderVariantCache::new(shaders(gpu)));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(acacia_render3d::RenderPlugin3D);
    // After the render core inserts the default settings, before the plugins
    // that build their pipelines at the sample count they name.
    app.add_resource(RenderTargetSettings {
        sample_count: 1,
        ..Default::default()
    });
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    app.add_plugin(acacia_material::UnlitPlugin);
    app.add_plugin(acacia_material::LitPlugin);
    app.add_plugin(acacia_material::PbrPlugin);
    app.add_plugin(acacia_line::LinePlugin);
    app.add_resource(ScreenSize::new(WIDTH, HEIGHT));
    app.add_resource(PixelsPerUnit(1.0));
    app.add_plugin(SpritePlugin);
    extend(&mut app);
    app.add_plugin(RenderPlugin2D);
    app.add_plugin(TilemapRenderPlugin2D);
    // A temporal resolve would add a pass no case times.
    assert!(
        app.world
            .resource_mut::<AcaciaRenderer>()
            .remove_feature("acacia::temporal_anti_aliasing")
    );
    app.add_plugin(InterleavedCamera2DPlugin);
    acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    app.world.register_component::<MeshFilter>("MeshFilter");
    app.world.register_component::<MeshRenderer>("MeshRenderer");
    let target = target.create(gpu, &mut app.world.resource_mut::<TextureStore>());
    app.add_resource(target);
    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera3D::default()
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color([1.0, 0.0, 0.0, 1.0])
            .with_projection_type(ProjectionType::Perspective { aspect: 1.0 })
            .with_lens(CameraLens {
                field_of_view: FRAC_PI_3,
                near_clip: 0.1,
                far_clip: 1000.0,
                ..CameraLens::default()
            }),
    );
    app.world.add_component(camera, WorldTransform3D::default());
    (app, camera)
}

pub(crate) fn white() -> PbrMaterial {
    PbrMaterial::default().with_base_color(acacia_core::Color::WHITE)
}

/// [`base_app`] looking at the white wall's [`FACE`] from 12 units in front.
pub(crate) fn wall_app(gpu: &GpuDevice, target: FrameTargetDescriptor) -> (App, Entity) {
    let (mut app, camera) = base_app(gpu, target);
    spawn_box(
        &mut app,
        white(),
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vec3::new(-16.0, 0.0, 10.0))
            .with_local_rotation(Quat::IDENTITY)
            .with_local_scale(Vec3::new(32.0, 32.0, 1.0))
            .to_world(),
    );
    // An exposure a lamp of a few hundred lumens shows under.
    let mut view = app.world.get_component_mut::<Camera3D>(camera).unwrap();
    let mut exposure = view.exposure();
    exposure.ev100 = 0.0;
    view.set_exposure(exposure);
    *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() = acacia_ecs::Transform3D::identity()
        .with_local_position(FACE + 12.0 * Vec3::Z)
        .with_local_rotation(Quat::from_rotation_y(PI))
        .with_local_scale(Vec3::ONE)
        .to_world();
    (app, camera)
}

pub(crate) fn configure_shadows(app: &mut App, gpu: &GpuDevice, config: ShadowConfig) {
    let model_layout = app
        .world
        .resource::<acacia_material::ShadowDepthPipelineRes>()
        .model_bg_layout;
    let shaders = app.world.resource::<ShaderVariantCache>().library().clone();
    let mut buffers = app.world.remove_resource::<acacia_gpu::BufferStore>().unwrap();
    let pipeline = acacia_material::ShadowDepthPipelineRes::new(
        gpu,
        &shaders,
        &mut buffers,
        &app.world.resource::<acacia_gpu::BindGroupStore>(),
        model_layout,
        &config,
    )
    .unwrap();
    app.world.insert_resource(acacia_light3d::shadow::ShadowUniformBuffer {
        buffer: pipeline.shadow_uniform_buffer,
    });
    app.world.insert_resource(pipeline);
    app.world.insert_resource(buffers);
    app.world.insert_resource(config);
}

/// Apply an authored 3D renderer naming `path` and turning on `feature`.
fn author(app: &mut App, path: i64, feature: &str) {
    let config = AcaciaRendererConfig {
        asset_type: Some("AcaciaRenderer3DAsset".into()),
        rendering_path: Some(path),
        settings: Default::default(),
        features: vec![AcaciaRenderFeatureConfig {
            id: feature.to_string(),
            enabled: true,
            settings: acacia_binary::Table::new(),
            event: None,
            order: None,
        }],
        drawn_pass_tags: Vec::new(),
    };
    apply_authored_pipeline(&mut app.world, &config).expect("the authored renderer applies");
}

/// The wall, a box in front of it and a directional light with four PCSS
/// cascades, or with `contact` half-resolution contact shadows and no cascades.
/// Returns the app and the light.
pub(crate) fn shadow_scene(gpu: &GpuDevice, contact: bool) -> (App, Entity) {
    let (mut app, _) = wall_app(gpu, FrameTargetDescriptor::game_view(WIDTH, HEIGHT));
    if contact {
        app.add_plugin(AdvancedRenderingPlugin::with_config(AdvancedRenderingConfig {
            contact_shadows: Some(Default::default()),
            ..Default::default()
        }));
    }
    let distance = if contact { 0.2 } else { 4.0 };
    let size = if contact { 0.2 } else { 2.0 };
    spawn_box(
        &mut app,
        white(),
        acacia_ecs::Transform3D::identity()
            .with_local_position(FACE + Vec3::new(-distance, 0.0, distance))
            .with_local_rotation(Quat::IDENTITY)
            .with_local_scale(Vec3::splat(size))
            .to_world(),
    );
    let light = app.world.spawn();
    app.world.add_component(
        light,
        DirectionalLight3D::default()
            .with_intensity(2.0)
            .unwrap()
            .with_casts_shadows(!contact)
            .with_contact_shadows(contact),
    );
    app.world.add_component(
        light,
        acacia_ecs::Transform3D::identity()
            .with_local_rotation(Quat::from_rotation_y(3.0 * FRAC_PI_4))
            .to_world(),
    );
    configure_shadows(
        &mut app,
        gpu,
        ShadowConfig {
            cascade_count: 4,
            atlas_size: 2048,
            max_distance: 100.0,
            depth_bias: 0.0001,
            filter: ShadowFilter::Pcss,
            ..Default::default()
        },
    );
    (app, light)
}

pub(crate) fn set_cascades(app: &mut App, light: Entity, enabled: bool) {
    app.world
        .get_component_mut::<DirectionalLight3D>(light)
        .unwrap()
        .set_casts_shadows(enabled);
}

/// The wall filling the view, lit deferred or `forward` by eight shadowless
/// rect lights that all reach every pixel. Returns the app and the lights.
pub(crate) fn rect_light_scene(gpu: &GpuDevice, forward: bool) -> (App, [Entity; 8]) {
    let (mut app, camera) = wall_app(
        gpu,
        FrameTargetDescriptor::game_view(WIDTH, HEIGHT).with_debug_readback(),
    );
    if forward {
        author(&mut app, 1, "acacia::light_clusters");
    }
    let aspect = WIDTH as f32 / HEIGHT as f32;
    let mut view = app.world.get_component_mut::<Camera3D>(camera).unwrap();
    view.set_projection_type(ProjectionType::Perspective { aspect });
    let lens = view.lens();
    view.set_lens(CameraLens {
        field_of_view: FRAC_PI_3,
        near_clip: 0.1,
        far_clip: 1000.0,
        ..lens
    });
    let half_height = 12.0 * (FRAC_PI_3 * 0.5).tan();
    let half_width = half_height * aspect;
    assert!(
        half_width < 16.0 && half_height < 16.0,
        "the PBR wall must fill the view"
    );
    let corners = [
        Vec3::new(-half_width, -half_height, 0.0),
        Vec3::new(half_width, -half_height, 0.0),
        Vec3::new(-half_width, half_height, 0.0),
        Vec3::new(half_width, half_height, 0.0),
    ];
    let lights = std::array::from_fn(|index| {
        let light = RectLight::default()
            .with_intensity(800.0)
            .unwrap()
            .with_size(Vec2::new(2.0, 1.0))
            .unwrap()
            .with_casts_shadows(false)
            .with_contact_shadows(false);
        let transform = acacia_ecs::Transform3D::identity()
            .with_local_position(FACE + Vec3::new(index as f32 % 4.0 - 1.5, (index / 4) as f32 * 1.5 - 0.75, 6.0))
            .with_local_rotation(Quat::from_rotation_y(PI))
            .to_world();
        // The sphere and emitter half-space are convex; their four corners
        // enclose every point of the planar receiver in this camera's view.
        for corner in corners {
            let delta = FACE + corner - transform.position();
            assert!(delta.length() < light.range());
            assert!(delta.dot(transform.rotation() * Vec3::Z) > 0.0);
        }
        let entity = app.world.spawn();
        app.world.add_component(entity, light);
        app.world.add_component(entity, transform);
        entity
    });
    (app, lights)
}

pub(crate) fn set_rect_lights(app: &mut App, lights: [Entity; 8], enabled: bool) {
    for light in lights {
        assert!(app.world.set_component_enabled::<RectLight>(light, enabled));
    }
}

/// A strip of subsurface scattering covering 30 percent of the view, lit by one
/// shadowless directional light on the deferred path.
pub(crate) fn subsurface_scene(gpu: &GpuDevice) -> App {
    let (mut app, camera) = base_app(gpu, FrameTargetDescriptor::game_view(WIDTH, HEIGHT));
    spawn_box(
        &mut app,
        PbrMaterial::default()
            .with_base_color(acacia_core::Color::new(0.5, 0.5, 0.5, 1.0))
            .with_metallic(0.0)
            .with_roughness(1.0)
            .with_subsurface(acacia_material::Subsurface {
                profile: Some(loaded(acacia_material::engine::diffusion_profile_from_data(
                    acacia_material::engine::DiffusionProfileData {
                        scatter_color: Vec3::new(1.0, 0.4, 0.15),
                        scatter_distance: SCATTER_DISTANCE,
                        ..Default::default()
                    },
                ))),
                mask: 1.0,
                ..Default::default()
            }),
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vec3::new(0.0, 0.0, 4.0))
            .with_local_scale(Vec3::new(16.0 / 15.0, 4.0, 2.0))
            .to_world(),
    );
    let mut view = app.world.get_component_mut::<Camera3D>(camera).unwrap();
    view.set_projection_type(ProjectionType::Orthographic {
        left: -16.0 / 9.0,
        right: 16.0 / 9.0,
        bottom: -1.0,
        top: 1.0,
    });
    let lens = view.lens();
    view.set_lens(CameraLens {
        near_clip: 0.1,
        far_clip: 10.0,
        ..lens
    });
    let mut exposure = view.exposure();
    exposure.mode = Some(ExposureMode::Fixed);
    exposure.ev100 = 11.0;
    view.set_exposure(exposure);
    view.set_clear_color([0.0, 0.0, 0.0, 1.0]);
    let light = app.world.spawn();
    app.world.add_component(
        light,
        DirectionalLight3D::default()
            .with_intensity(10_000.0)
            .unwrap()
            .with_casts_shadows(false),
    );
    app.world.add_component(light, WorldTransform3D::default());
    author(&mut app, 2, "acacia::subsurface");
    app
}

/// `count` white cubes in a square grid across the view, sharing one mesh and
/// one material, drawn on the deferred path. Nothing moves.
pub(crate) fn opaque_scene(gpu: &GpuDevice, count: usize) -> App {
    let (mut app, _) = base_app(gpu, FrameTargetDescriptor::game_view(WIDTH, HEIGHT));
    let material = add_material(&mut app, white());
    let mesh = loaded(cube_mesh());
    // The grid spans 50 units 50 units away, inside the 60 degree view.
    let mut side = count.isqrt();
    if side * side < count {
        side += 1;
    }
    let spacing = 50.0 / side as f32;
    for index in 0..count {
        let cell = Vec2::new((index % side) as f32, (index / side) as f32);
        let centre = (cell + 0.5) * spacing - 25.0;
        spawn_mesh(
            &mut app,
            mesh.clone(),
            material,
            acacia_ecs::Transform3D::identity()
                .with_local_position(centre.extend(50.0))
                .with_local_rotation(Quat::IDENTITY)
                .with_local_scale(Vec3::splat(spacing * 0.8))
                .to_world(),
        );
    }
    app
}

/// `count` alpha-blended unlit cubes in a square grid across the view, at
/// staggered depths so the transparent pass sorts them back to front.
pub(crate) fn transparent_scene(gpu: &GpuDevice, count: usize) -> App {
    let (mut app, _) = base_app(gpu, FrameTargetDescriptor::game_view(WIDTH, HEIGHT));
    let material = add_unlit_material(
        &mut app,
        UnlitMaterial::default()
            .with_base_color(acacia_core::Color::new(0.2, 0.6, 0.9, 0.5))
            .with_alpha_mode(AlphaMode::Blend),
    );
    let mesh = loaded(cube_mesh());
    let mut side = count.isqrt();
    if side * side < count {
        side += 1;
    }
    let spacing = 50.0 / side as f32;
    for index in 0..count {
        let cell = Vec2::new((index % side) as f32, (index / side) as f32);
        let centre = (cell + 0.5) * spacing - 25.0;
        let depth = 50.0 + (index % 16) as f32 * 0.25;
        spawn_mesh(
            &mut app,
            mesh.clone(),
            material,
            acacia_ecs::Transform3D::identity()
                .with_local_position(centre.extend(depth))
                .with_local_rotation(Quat::IDENTITY)
                .with_local_scale(Vec3::splat(spacing * 0.8))
                .to_world(),
        );
    }
    app
}

/// `count` alpha-blended billboards in a square grid across the view, at
/// staggered depths so each billboard faces the camera and sorts back to front.
pub(crate) fn billboard_scene(gpu: &GpuDevice, count: usize) -> App {
    let (mut app, _) = base_app(gpu, FrameTargetDescriptor::game_view(WIDTH, HEIGHT));
    let material = add_unlit_material(
        &mut app,
        UnlitMaterial::default()
            .with_base_color(acacia_core::Color::new(0.9, 0.6, 0.2, 0.5))
            .with_alpha_mode(AlphaMode::Blend),
    );
    let mut side = count.isqrt();
    if side * side < count {
        side += 1;
    }
    let spacing = 50.0 / side as f32;
    for index in 0..count {
        let cell = Vec2::new((index % side) as f32, (index / side) as f32);
        let centre = (cell + 0.5) * spacing - 25.0;
        let depth = 50.0 + (index % 16) as f32 * 0.25;
        let entity = app.world.spawn();
        app.world.add_component(
            entity,
            BillboardRenderer::default()
                .with_material(material)
                .with_size(Vec2::splat(spacing * 0.8)),
        );
        app.world.add_component(
            entity,
            acacia_ecs::Transform3D::identity()
                .with_local_position(centre.extend(depth))
                .with_local_rotation(Quat::IDENTITY)
                .with_local_scale(Vec3::ONE)
                .to_world(),
        );
    }
    app
}

pub(crate) fn set_subsurface(app: &mut App, enabled: bool) {
    assert!(
        app.world
            .resource_mut::<AcaciaRenderer>()
            .set_feature_enabled("acacia::subsurface", enabled)
    );
}

/// Side of the tile atlas, in pixels.
const TILE_ATLAS: u32 = 256;

/// `layers` tilemaps of `side` by `side` cells, every cell holding a tile,
/// seen whole-screen by a 2D camera at the middle of the map, one pixel to
/// a unit. Orthogonal cells are 16 pixels square; isometric ones 32 by 16.
pub(crate) fn tilemap_scene(gpu: &GpuDevice, side: u32, layers: u32, iso: bool) -> App {
    let target = FrameTargetDescriptor::game_view(WIDTH, HEIGHT).with_usage(TextureUsages::COPY_SRC);
    let (mut app, camera3d) = base_app(gpu, target);
    assert!(app.world.despawn(camera3d));
    let (projection, tile) = if iso {
        (TilemapProjection::Isometric, UVec2::new(32, 16))
    } else {
        (TilemapProjection::Orthogonal, UVec2::splat(16))
    };
    let mut textures = app.world.resource_mut::<TextureStore>();
    let texture = textures.create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: TILE_ATLAS,
                height: TILE_ATLAS,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8UnormSrgb,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        )
        .with_label("render_pass_tile_atlas"),
    );
    let texels: Vec<u8> = (0..TILE_ATLAS * TILE_ATLAS)
        .flat_map(|texel| [(texel % TILE_ATLAS) as u8, (texel / TILE_ATLAS) as u8, 128, 255])
        .collect();
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: textures.texture(texture).unwrap(),
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &texels,
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(TILE_ATLAS * 4),
            rows_per_image: Some(TILE_ATLAS),
        },
        Extent3d {
            width: TILE_ATLAS,
            height: TILE_ATLAS,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    let columns = TILE_ATLAS / tile.x;
    let tiles = columns * (TILE_ATLAS / tile.y);
    let tileset = loaded(acacia_tilemap::engine::tilemap2d::new_tileset_2d(
        loaded(acacia_render2d::engine::texture_atlas_from_data(
            acacia_render2d::engine::TextureAtlasData {
                gpu_texture: Some(texture),
                width: TILE_ATLAS,
                height: TILE_ATLAS,
                ..Default::default()
            },
        )),
        tile,
        (0..tiles)
            .map(|index| {
                let min = (UVec2::new(index % columns, index / columns) * tile).as_vec2();
                TileDef2D::from_rect(Rect::from_min_max(min, min + tile.as_vec2()))
            })
            .collect(),
    ));

    let middle = IVec2::splat(side as i32 / 2);
    let centre = Tilemap2D::empty(
        tileset.clone(),
        Handle::new(AssetId::new()),
        RectInt::default(),
        SortLayer::new(0),
        SortOrder::new(0),
    )
    .with_projection(projection)
    .tile_to_local(middle, &tileset.get().expect("the tileset is loaded"), 1.0);
    let camera = app.world.spawn();
    app.world.add_component(camera, Camera2D::default());
    app.world.add_component(
        camera,
        acacia_ecs::Transform2D::identity()
            .with_local_position(centre)
            .to_world(),
    );

    app.world.register_component::<Tilemap2D>("Tilemap2D");
    for layer in 0..layers {
        let cells = (0..side * side)
            .map(|cell| TileCell2D::new((cell * 7 + layer * 13) % tiles))
            .collect();
        let tilemap = Tilemap2D::with_tiles(
            tileset.clone(),
            Handle::new(AssetId::new()),
            RectInt::new(IVec2::ZERO, IVec2::splat(side as i32)),
            SortLayer::new(0),
            SortOrder::new(layer as i16),
            cells,
        )
        .unwrap()
        .with_projection(projection);
        let entity = app.world.spawn();
        app.world.add_component(entity, tilemap);
        app.world.add_component(entity, WorldTransform2D::default());
    }
    app
}

/// The points of each line of [`line_scene`].
const LINE_POINTS: usize = 64;

/// `count` waving lines of [`LINE_POINTS`] points, each about a pixel wide,
/// stacked from the bottom of the view to its top.
pub(crate) fn line_scene(gpu: &GpuDevice, count: usize) -> App {
    let (mut app, _) = base_app(gpu, FrameTargetDescriptor::game_view(WIDTH, HEIGHT));
    for index in 0..count {
        let row = index as f32 / count as f32;
        let points = (0..LINE_POINTS)
            .map(|point| {
                let along = point as f32 / (LINE_POINTS - 1) as f32;
                let wave = 0.1 * (40.0 * along + 7.0 * row).sin();
                Vec3::new(10.0 * along - 5.0, 5.0 * row - 2.5 + wave, 10.0)
            })
            .collect();
        let line = app.world.spawn();
        app.world.add_component(
            line,
            LineRenderer::default()
                .with_positions(points)
                .with_start_width(0.01)
                .with_end_width(0.01),
        );
    }
    app
}

/// The particles an indie, an AA or an AAA game draws at once: its CPU
/// emitters and the particles each holds. Trails hold a quarter as many.
#[derive(Clone, Copy)]
pub(crate) struct ParticleScale {
    pub(crate) emitters: u32,
    pub(crate) particles: u32,
}

pub(crate) const PARTICLES_INDIE: ParticleScale = ParticleScale {
    emitters: 8,
    particles: 256,
};
pub(crate) const PARTICLES_AA: ParticleScale = ParticleScale {
    emitters: 32,
    particles: 1024,
};
/// Just under the default global budget of 100,000 particles.
pub(crate) const PARTICLES_AAA: ParticleScale = ParticleScale {
    emitters: 64,
    particles: 1536,
};

/// Seconds a particle lives. The emitters spawn at the rate that keeps them
/// full.
const PARTICLE_LIFETIME: f32 = 2.0;
/// The fixed step that fills the particle scenes, so every run draws the
/// same particles.
const PARTICLE_STEP: f32 = 1.0 / 30.0;

/// A looping spray of `particles` from a unit sphere: sorted billboards, or
/// unsorted half-second trails.
fn particle_effect(particles: u32, trail: bool) -> ParticleEffect {
    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = particles;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).looping = true;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).simulation_space = SimulationSpace::World;
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time =
        ParticleValue::constant(particles as f32 / PARTICLE_LIFETIME);
    *acacia_vfx::engine::effect::shape_mut(&mut effect) = EmitterShapeDesc::Sphere { radius: 1.0 };
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(PARTICLE_LIFETIME);
    acacia_vfx::engine::effect::initial_mut(&mut effect).speed = ParticleValue::constant(1.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).size = ParticleValue::constant(0.3);
    if trail {
        acacia_vfx::engine::effect::render_mut(&mut effect).mode = RenderMode::Trail;
        acacia_vfx::engine::effect::render_mut(&mut effect).trail.lifetime = 0.5;
    } else {
        acacia_vfx::engine::effect::render_mut(&mut effect).sort = SortMode::ByDistance;
    }
    effect
}

/// [`base_app`] with `scale`'s CPU emitters on a grid 25 units in front of
/// the camera, drawing sorted billboards or, with `trail`, trails. Returns
/// once every emitter is full, its buffers exist, and its draw pipelines are
/// compiled.
pub(crate) fn particle_scene(gpu: &GpuDevice, scale: ParticleScale, trail: bool) -> App {
    particle_scene_with_warmup(gpu, scale, trail, true)
}

#[allow(dead_code, reason = "only async pipeline compilation tests leave pipelines unwarmed")]
pub(crate) fn particle_scene_unwarmed(gpu: &GpuDevice, scale: ParticleScale, trail: bool) -> App {
    particle_scene_with_warmup(gpu, scale, trail, false)
}

fn particle_scene_with_warmup(gpu: &GpuDevice, scale: ParticleScale, trail: bool, warm_pipelines: bool) -> App {
    let (mut app, _) = base_app(
        gpu,
        FrameTargetDescriptor::game_view(WIDTH, HEIGHT).with_debug_readback(),
    );
    app.add_plugin(ParticlePlugin3D);
    app.add_plugin(ParticleRenderPlugin3D);
    let particles = if trail { scale.particles / 4 } else { scale.particles };
    let effect = acacia_binary::to_value(particle_effect(particles, trail)).expect("the effect serializes");
    let id = AssetId::new();
    app.world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<ParticleEffect>(
            id,
            &acacia_binary::binary_value::encode(&effect).expect("the effect encodes"),
        );
    let side = (scale.emitters as f32).sqrt().ceil() as u32;
    let spacing = 24.0 / side as f32;
    let emitters: Vec<Entity> = (0..scale.emitters)
        .map(|index| {
            let mut emitter = CpuParticleSystem3D::from_ref(AssetRef::new(id));
            emitter.set_seed(u64::from(index));
            let cell = Vec2::new((index % side) as f32, (index / side) as f32) + 0.5;
            let entity = app.world.spawn();
            app.world.add_component(entity, emitter);
            app.world.add_component(
                entity,
                acacia_ecs::Transform3D::identity()
                    .with_local_position((cell * spacing - 12.0).extend(25.0))
                    .to_world(),
            );
            entity
        })
        .collect();
    let steps = (PARTICLE_LIFETIME / PARTICLE_STEP) as usize + 15;
    for _ in 0..steps {
        acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
            .advance_seconds_before_schedule(PARTICLE_STEP);
        app.run_frame(FrameExecution::UpdateOnly);
    }
    let live: u32 = emitters
        .iter()
        .map(|&entity| {
            app.world
                .get_component::<CpuParticleSystem3D>(entity)
                .expect("the emitter exists")
                .particle_count()
        })
        .sum();
    assert!(
        live >= scale.emitters * particles * 9 / 10,
        "the particle scene must fill its emitters, holds {live}"
    );
    // The first draws create the buffers the later frames reuse; benchmarks
    // warm the draw pipelines so `vfx_billboard` never times an unbuilt pass.
    let mut run_setup = || {
        for _ in 0..2 {
            app.run_frame(FrameExecution::RenderOnly);
            gpu.poll_wait().expect("the particle draw completes");
        }
    };
    if warm_pipelines {
        gpu.pipeline_cache().warmup(run_setup);
    } else {
        run_setup();
    }
    app
}

/// Side of a sprite benchmark atlas, in pixels.
const SPRITE_ATLAS: u32 = 64;

/// `count` sprites across `atlases` atlases, a quarter inside the 1080p view
/// and the rest outside, half with `YSort`, seen by a 2D camera at the origin.
pub(crate) fn sprite_scene(gpu: &GpuDevice, count: u32, atlases: u32) -> App {
    sprite_scene_with(gpu, count, atlases, |_| {})
}

/// [`sprite_scene`] in an app with the plugins `extend` adds.
fn sprite_scene_with(gpu: &GpuDevice, count: u32, atlases: u32, extend: impl FnOnce(&mut App)) -> App {
    let target = FrameTargetDescriptor::game_view(WIDTH, HEIGHT).with_usage(TextureUsages::COPY_SRC);
    let (mut app, camera3d) = base_app_with(gpu, target, extend);
    assert!(app.world.despawn(camera3d));

    let camera = app.world.spawn();
    app.world.add_component(camera, Camera2D::default());
    app.world.add_component(camera, WorldTransform2D::default());

    let mut atlas_handles = Vec::with_capacity(atlases as usize);
    for atlas_idx in 0..atlases {
        let texture = {
            let mut textures = app.world.resource_mut::<TextureStore>();
            textures.create(
                gpu,
                &TextureDescriptor::new(
                    Extent3d {
                        width: SPRITE_ATLAS,
                        height: SPRITE_ATLAS,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    TextureFormat::Rgba8UnormSrgb,
                    TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                )
                .with_label("render_pass_sprite_atlas"),
            )
        };
        let r = 64 + ((atlas_idx * 47) % 192) as u8;
        let g = 64 + ((atlas_idx * 97) % 192) as u8;
        let b = 96 + ((atlas_idx * 53) % 160) as u8;
        let texels: Vec<u8> = [r, g, b, 255].repeat((SPRITE_ATLAS * SPRITE_ATLAS) as usize);
        let textures = app.world.resource::<TextureStore>();
        gpu.write_texture(
            acacia_gpu::api::TexelCopyTextureInfo {
                texture: textures.texture(texture).unwrap(),
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            &texels,
            BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(SPRITE_ATLAS * 4),
                rows_per_image: Some(SPRITE_ATLAS),
            },
            Extent3d {
                width: SPRITE_ATLAS,
                height: SPRITE_ATLAS,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
        drop(textures);
        atlas_handles.push(loaded(acacia_render2d::engine::texture_atlas_from_data(
            acacia_render2d::engine::TextureAtlasData {
                gpu_texture: Some(texture),
                width: SPRITE_ATLAS,
                height: SPRITE_ATLAS,
                ..Default::default()
            },
        )));
    }

    let sprites: Vec<Handle<Sprite>> = atlas_handles
        .into_iter()
        .map(|atlas| {
            loaded(acacia_render2d::engine::sprite_from_atlas(
                atlas,
                Rect::from_min_max(Vec2::ZERO, Vec2::splat(SPRITE_ATLAS as f32)),
                Vec2::splat(0.5),
                1.0,
            ))
        })
        .collect();

    let mut state = 0x9E37_79B9_7F4A_7C15_u64 ^ u64::from(count);
    let mut next_unit = || -> f32 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state & 0xFFFF) as f32 / 65535.0
    };

    for i in 0..count {
        let position = if i == 0 {
            Vec2::ZERO
        } else if i % 4 == 0 {
            Vec2::new((next_unit() * 2.0 - 1.0) * 900.0, (next_unit() * 2.0 - 1.0) * 500.0)
        } else {
            Vec2::new(2000.0 + next_unit() * 6000.0, (next_unit() * 2.0 - 1.0) * 4000.0)
        };
        let sprite = sprites[(i % atlases) as usize].clone();
        let renderer = SpriteRenderer::new(sprite)
            .with_sort_layer(SortLayer::new((i % 2) as u8))
            .with_sort_order(SortOrder::new(((i % 4) as i16) - 1));
        let entity = app.world.spawn();
        app.world.add_component(entity, renderer);
        app.world.add_component(
            entity,
            acacia_ecs::Transform2D::identity()
                .with_local_position(position)
                .to_world(),
        );
        if i % 2 == 0 {
            app.world.add_component(entity, YSort);
        }
    }
    app
}

/// Time the app's GPU passes from its next frame on.
pub(crate) fn start_timing(app: &mut App, gpu: &GpuDevice) {
    app.world
        .insert_resource(GpuProfiler::new(gpu).expect("GPU timestamps required for timing"));
    app.world.insert_resource(acacia_app::PendingGpuPassTimings(Vec::new()));
}

/// Render one frame. Returns the CPU time its update and recording took, and
/// its passes with the microseconds each took the GPU.
pub(crate) fn timed_frame(app: &mut App, gpu: &GpuDevice) -> (Duration, Vec<(String, f64)>) {
    let start = Instant::now();
    app.run_frame(FrameExecution::UpdateAndRender);
    let cpu = start.elapsed();
    gpu.poll_wait().expect("frame submission completes");
    let mut frames = std::mem::take(&mut app.world.resource_mut::<acacia_app::PendingGpuPassTimings>().0);
    frames.extend(app.world.resource_mut::<GpuProfiler>().resolve(gpu).unwrap());
    assert!(!frames.is_empty(), "the output must produce GPU timestamp results");
    let passes = frames
        .into_iter()
        .flat_map(|frame| frame.passes)
        .map(|pass| (pass.name, pass.duration_us))
        .collect();
    (cpu, passes)
}

/// Render one frame. Returns its passes and the microseconds each took the GPU.
pub(crate) fn frame_passes(app: &mut App, gpu: &GpuDevice) -> Vec<(String, f64)> {
    timed_frame(app, gpu).1
}

/// The microseconds of `passes` that `selects` names.
pub(crate) fn pass_time(passes: &[(String, f64)], selects: impl Fn(&str) -> bool) -> f64 {
    passes.iter().filter(|(name, _)| selects(name)).map(|(_, us)| us).sum()
}
