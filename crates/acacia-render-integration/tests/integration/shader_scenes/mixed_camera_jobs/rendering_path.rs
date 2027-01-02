//! A Camera3D drawing with the rendering path its authored renderer names.

use acacia_core::engine::ToScript;
use acacia_core::{AlphaMode, AssetId, Quaternion, Vector3};
use std::f32::consts::{FRAC_PI_4, PI};

use acacia_app::{App, FrameExecution};
use acacia_ecs::WorldTransform3D;
use acacia_gpu::GpuDevice;
use acacia_light3d::{DirectionalLight3D, PointLight3D};
use acacia_material::{
    AdvancedRenderingConfig, AdvancedRenderingPlugin, MaterialStore, PbrMaterial, ShadingPath, Specular,
};
use acacia_mesh::primitives::cube_mesh;
use acacia_post::{SsaoConfig, SsrConfig};
use acacia_render::AcaciaRenderer;
use acacia_render::config::{AcaciaRenderFeatureConfig, AcaciaRendererConfig, apply_authored_pipeline};
use acacia_render3d::{Camera3D, MaterialId, MeshRenderer};
use glam::{Quat, Vec3};

use super::decals::decal_pixel;
use super::{Extra, NO_EXTRA, Pixel, SIZE, glowing_blue, loaded, pixel, render, world_space_app, world_space_pixels};

mod area_shadows;
mod contact_shadows;
mod light_bake_mode;
mod light_cookies;
mod lobes;
mod local_shadow_bias;
mod occlusion;
mod shadow_casting_mode;
mod shadow_clearing;
mod sun_shadow_bias;
#[cfg(feature = "acacia-terrain3d")]
mod terrain_shadows;

fn configure_shadows(app: &mut App, gpu: &GpuDevice, config: acacia_light3d::ShadowConfig) {
    let model_layout = app
        .world
        .resource::<acacia_material::ShadowDepthPipelineRes>()
        .model_bg_layout;
    let shaders = app
        .world
        .resource::<acacia_shader::ShaderVariantCache>()
        .library()
        .clone();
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

/// Apply an authored 3D renderer naming `path` and turning on `features`.
fn author(app: &mut App, path: acacia_render::RenderingPath, features: &[&str]) {
    let config = AcaciaRendererConfig {
        asset_type: Some("acacia.render.renderer3d".into()),
        rendering_path: Some(acacia_render::engine::rendering_path_authored(path)),
        settings: Default::default(),
        features: features
            .iter()
            .map(|id| AcaciaRenderFeatureConfig {
                id: (*id).to_string(),
                enabled: true,
                settings: acacia_binary::Table::new(),
                event: None,
                order: None,
            })
            .collect(),
        drawn_pass_tags: Vec::new(),
    };
    apply_authored_pipeline(&mut app.world, &config).expect("the authored renderer applies");
    let pipeline = app.world.resource::<AcaciaRenderer>();
    let on = |id: &str| {
        pipeline
            .feature_info()
            .iter()
            .any(|feature| feature.id == id && feature.enabled)
    };
    assert_eq!(
        on("acacia::gbuffer"),
        path == acacia_render::RenderingPath::Deferred,
        "the G-buffer on path {path:?}"
    );
}

/// The screen-space and decal features, which read the G-buffer.
fn add_advanced(app: &mut App) {
    app.add_plugin(AdvancedRenderingPlugin::with_config(AdvancedRenderingConfig {
        ssao: Some(SsaoConfig::default()),
        ssr: Some(SsrConfig::default()),
        decals: true,
        ..Default::default()
    }));
}

pub(super) const FORWARD: Extra = Extra {
    registries: &[],
    setup: |app| author(app, acacia_render::RenderingPath::Forward, &[]),
};

pub(super) const FORWARD_PLUS: Extra = Extra {
    registries: &[],
    setup: |app| {
        author(
            app,
            acacia_render::RenderingPath::ForwardPlus,
            &["acacia::light_clusters"],
        )
    },
};

/// The screen-space and decal features the plugins add.
const ADVANCED: Extra = Extra {
    registries: &[],
    setup: add_advanced,
};

pub(super) const ADVANCED_FORWARD: Extra = Extra {
    registries: &[],
    setup: |app| {
        add_advanced(app);
        author(app, acacia_render::RenderingPath::Forward, &[]);
    },
};

const ADVANCED_DEFERRED: Extra = Extra {
    registries: &[],
    setup: |app| {
        add_advanced(app);
        author(app, acacia_render::RenderingPath::Deferred, &[]);
    },
};

/// Author a deferred renderer.
fn deferred(app: &mut App) {
    author(app, acacia_render::RenderingPath::Deferred, &[]);
}

/// Author a deferred renderer, then switch it to the forward path and back,
/// drawing a frame on each path.
fn deferred_then_forward_then_deferred(app: &mut App) {
    author(app, acacia_render::RenderingPath::Deferred, &[]);
    app.run_frame(FrameExecution::UpdateAndRender);
    author(app, acacia_render::RenderingPath::Forward, &[]);
    app.run_frame(FrameExecution::UpdateAndRender);
    author(app, acacia_render::RenderingPath::Deferred, &[]);
}

const ADVANCED_SWITCHED: Extra = Extra {
    registries: &[],
    setup: |app| {
        add_advanced(app);
        deferred_then_forward_then_deferred(app);
    },
};

/// The ids of the features the pipeline of the [`world_space_app`] with
/// what `extra` adds draws a frame with.
fn enabled_ids(gpu: &GpuDevice, extra: Extra) -> Vec<&'static str> {
    let (mut app, _, _, _) = world_space_app(gpu, 1, glowing_blue(), extra);
    app.run_frame(FrameExecution::UpdateAndRender);
    let pipeline = app.world.resource::<AcaciaRenderer>();
    pipeline
        .feature_info()
        .iter()
        .filter(|feature| feature.enabled)
        .map(|feature| feature.id)
        .collect()
}

/// Check that the [`world_space_pixels`] of the [`glowing_blue`] box with
/// what `extra` adds are the ones drawn with what `unauthored` adds, the
/// plugins' deferred pipeline.
fn check_same_as(gpu: &GpuDevice, extra: Extra, unauthored: Extra) {
    let want = world_space_pixels(gpu, 1, &glowing_blue(), None, &[], unauthored);
    let looks = [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite];
    assert!(
        looks.iter().zip(want).all(|(looks, got)| looks.matches(got)),
        "got {want:?} unauthored, want {looks:?}"
    );
    assert_eq!(world_space_pixels(gpu, 1, &glowing_blue(), None, &[], extra), want);
}

#[test]
fn a_forward_renderer_draws_pbr_without_the_g_buffer() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    check_same_as(&gpu, FORWARD, NO_EXTRA);
}

#[test]
fn a_forward_plus_renderer_draws_pbr_beside_its_clustered_lights() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    check_same_as(&gpu, FORWARD_PLUS, NO_EXTRA);
}

#[test]
fn a_forward_renderer_draws_the_screen_space_features_from_its_prepass() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let drawn = enabled_ids(&gpu, ADVANCED_FORWARD);
    for id in [
        "acacia::depth_normal_prepass",
        "acacia::depth_copy",
        "acacia::ssao",
        "acacia::ssr",
    ] {
        assert!(drawn.contains(&id), "{id} not drawn on forward: {drawn:?}");
    }
    for id in ["acacia::gbuffer", "acacia::decal", "acacia::deferred_lighting"] {
        assert!(!drawn.contains(&id), "{id} drawn on forward: {drawn:?}");
    }
    // The emissive box looks as it does with them on the deferred path.
    check_same_as(&gpu, ADVANCED_FORWARD, ADVANCED);
}

#[test]
fn a_deferred_renderer_keeps_the_features_that_read_the_g_buffer() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    check_same_as(&gpu, ADVANCED_DEFERRED, ADVANCED);
}

#[test]
fn a_renderer_switched_to_forward_and_back_draws_as_one_authored_deferred() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    assert_eq!(
        enabled_ids(&gpu, ADVANCED_SWITCHED),
        enabled_ids(&gpu, ADVANCED_DEFERRED)
    );
    // The decal, which only the deferred path draws, shows the difference.
    let want = decal_pixel(&gpu, deferred);
    assert!(Pixel::Reddish.matches(want), "got {want:?} authored deferred");
    assert_eq!(decal_pixel(&gpu, deferred_then_forward_then_deferred), want);
}

/// The middle of the face of the box of a [`world_space_app`] that its
/// Camera3D sees.
const FACE: Vec3 = Vec3::new(-16.0, 0.0, 10.5);

/// The middle pixel the Camera3D of the [`world_space_app`] with what `extra`
/// adds draws at `sample_count` samples per pixel, looking at [`FACE`] from
/// 120 units in front of it, with the box of `material` and what `lights`
/// adds. A half-float depth that far away is 27 units out.
fn face_pixel(
    gpu: &GpuDevice,
    sample_count: u32,
    extra: Extra,
    material: PbrMaterial,
    lights: impl Fn(&mut App),
) -> [u8; 4] {
    let (mut app, target, camera3d, _) = world_space_app(gpu, sample_count, material, extra);
    face_view(&mut app, camera3d, 120.0);
    lights(&mut app);
    let pixels = render(&mut app, &target, gpu);
    pixel(&pixels, SIZE / 2)
}

fn face_view(app: &mut App, camera3d: acacia_ecs::Entity, distance: f32) {
    // An exposure a lamp of a few hundred lumens shows under.
    {
        let mut cam = app.world.get_component_mut::<Camera3D>(camera3d).unwrap();
        let mut exposure = cam.exposure();
        exposure.ev100 = 0.0;
        cam.set_exposure(exposure).unwrap();
    }
    *app.world.get_component_mut::<WorldTransform3D>(camera3d).unwrap() = acacia_ecs::Transform3D::identity()
        .with_local_position((FACE + distance * Vec3::Z).to_script())
        .with_local_rotation(Quat::from_rotation_y(PI).to_script())
        .with_local_scale(Vector3::ONE)
        .to_world();
}

fn white() -> PbrMaterial {
    PbrMaterial::default().with_base_color(acacia_core::Color::WHITE)
}

/// A black, smooth dielectric, which the [`lamp`] lights only through its
/// highlight. Its roughness of 0.4 is exact in the G-buffer's eight bits.
fn glossy_black() -> PbrMaterial {
    PbrMaterial::default()
        .with_base_color(acacia_core::Color::BLACK)
        .with_roughness(0.4)
}

/// [`glossy_black`] with a diamond's index of refraction, whose F0 of 0.17
/// is four times the 0.04 of the default 1.5.
fn diamond() -> PbrMaterial {
    let mut material = glossy_black();
    material.set_specular(Specular {
        ior: 2.4,
        ..Default::default()
    });
    material
}

fn no_lights(_: &mut App) {}

/// A point light 2 units in front of [`FACE`].
fn lamp(app: &mut App) {
    let lamp = app.world.spawn();
    app.world.add_component(
        lamp,
        PointLight3D::default()
            .with_intensity(200.0)
            .unwrap()
            .with_range(15.0)
            .unwrap()
            .with_casts_shadows(false),
    );
    app.world.add_component(
        lamp,
        acacia_ecs::Transform3D::identity()
            .with_local_position((FACE + 2.0 * Vec3::Z).to_script())
            .to_world(),
    );
}

/// A shadowed sun of 2 lux travelling along +x and down onto [`FACE`] at
/// 45 degrees.
fn sun(app: &mut App) {
    let sun = app.world.spawn();
    app.world.add_component(
        sun,
        DirectionalLight3D::default()
            .with_intensity(2.0)
            .unwrap()
            .with_casts_shadows(true),
    );
    app.world.add_component(
        sun,
        acacia_ecs::Transform3D::identity()
            .with_local_rotation(Quat::from_rotation_y(3.0 * FRAC_PI_4).to_script())
            .to_world(),
    );
}

/// The [`sun`] and a white box 8 units wide 20 units up its light from
/// [`FACE`], whose shadow covers 8 units around the middle of the face.
fn sun_and_occluder(app: &mut App) {
    sun(app);
    shadow_occluder(app, FACE + Vec3::new(-20.0, 0.0, 20.0), 8.0);
}

pub(super) fn shadow_occluder(app: &mut App, position: Vec3, size: f32) -> acacia_ecs::Entity {
    let material = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(material, white());
    let occluder = app.world.spawn();
    app.world.add_component(
        occluder,
        acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
    );
    app.world
        .add_component(occluder, MeshRenderer::default().with_material(material.into()));
    app.world.add_component(
        occluder,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::splat(size))
            .to_world(),
    );
    occluder
}

#[test]
fn a_deferred_renderer_lights_a_far_surface_where_a_forward_one_does() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for sample_count in [1, 4] {
        let unlit = face_pixel(&gpu, sample_count, FORWARD, white(), no_lights);
        let forward = face_pixel(&gpu, sample_count, FORWARD, white(), lamp);
        assert!(
            forward[1] >= unlit[1].saturating_add(64),
            "at {sample_count}x the lamp lights the box {forward:?} forward, unlit {unlit:?}"
        );
        let deferred = face_pixel(&gpu, sample_count, NO_EXTRA, white(), lamp);
        assert!(
            deferred.iter().zip(forward).all(|(d, f)| d.abs_diff(f) <= 8),
            "at {sample_count}x got {deferred:?} deferred, want {forward:?} as forward"
        );
    }
}

#[test]
fn a_forward_renderer_shadows_a_surface_as_a_deferred_one_does() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for sample_count in [1, 4] {
        let lit = face_pixel(&gpu, sample_count, NO_EXTRA, white(), sun);
        let deferred = face_pixel(&gpu, sample_count, NO_EXTRA, white(), sun_and_occluder);
        assert!(
            lit[1] >= deferred[1].saturating_add(64),
            "at {sample_count}x the occluder shadows the box {deferred:?} deferred, lit {lit:?}"
        );
        let forward = face_pixel(&gpu, sample_count, FORWARD, white(), sun_and_occluder);
        assert!(
            forward.iter().zip(deferred).all(|(f, d)| f.abs_diff(d) <= 8),
            "at {sample_count}x got {forward:?} forward, want {deferred:?} as deferred"
        );
    }
}

#[test]
fn a_deferred_renderer_reflects_an_index_of_refraction_as_a_forward_one_does() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for sample_count in [1, 4] {
        let plain = face_pixel(&gpu, sample_count, FORWARD, glossy_black(), lamp);
        let forward = face_pixel(&gpu, sample_count, FORWARD, diamond(), lamp);
        assert!(
            forward[1] >= plain[1].saturating_add(16),
            "at {sample_count}x the index of refraction brightens the highlight {forward:?} \
             forward, plain {plain:?}"
        );
        let deferred = face_pixel(&gpu, sample_count, NO_EXTRA, diamond(), lamp);
        assert!(
            deferred.iter().zip(forward).all(|(d, f)| d.abs_diff(f) <= 8),
            "at {sample_count}x got {deferred:?} deferred, want {forward:?} as forward"
        );
    }
    // The G-buffer carries the F0, so the deferred renderer drew it there.
    assert_eq!(diamond().shading_path(), ShadingPath::Deferred);
}

// An alpha-cutoff edge under multisampling: the alpha turns into sample
// coverage, so the edge where it crosses the cutoff blends as a triangle's
// edge does, on every rendering path.

/// A sheet glowing green at z = 20, wider than the Camera3D of the
/// [`world_space_app`] sees, whose alpha rises from 0 at world x = -100 to 1
/// at x = 100. Its cutoff of 0.3 ends it at x = -40, where the Camera3D sees
/// the clear past it, beyond the box and the sprite.
fn spawn_fading_sheet(app: &mut App) {
    let mut mesh = cube_mesh();
    let colors = acacia_mesh::engine::positions(&mesh)
        .iter()
        .map(|position| [1.0, 1.0, 1.0, position[0] + 0.5])
        .collect();
    acacia_mesh::engine::set_colors(&mut mesh, colors);
    let material = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        material,
        PbrMaterial::default()
            .with_base_color(acacia_core::Color::BLACK)
            .with_emissive_color([0.0, 1.0, 0.0])
            .with_emissive_strength(1.0 / super::emissive::default_pre_exposure())
            .with_alpha_mode(AlphaMode::Cutoff(0.3)),
    );
    let sheet = app.world.spawn();
    app.world
        .add_component(sheet, acacia_render3d::engine::mesh_filter_from_handle(loaded(mesh)));
    app.world
        .add_component(sheet, MeshRenderer::default().with_material(material.into()));
    app.world.add_component(
        sheet,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(0.0, 0.0, 20.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::new(200.0, 200.0, 1.0))
            .to_world(),
    );
}

/// The green of each pixel of the middle row the Camera3D of the
/// [`world_space_app`] draws the sheet in, at `sample_count` samples per
/// pixel, with what `extra` adds.
fn fading_row_green(gpu: &GpuDevice, sample_count: u32, extra: Extra) -> Vec<u8> {
    let (mut app, target, _, _) = world_space_app(gpu, sample_count, glowing_blue(), extra);
    spawn_fading_sheet(&mut app);
    let pixels = render(&mut app, &target, gpu);
    (0..SIZE).map(|x| pixel(&pixels, x)[1]).collect()
}

/// Check that the sheet's edge, a step from the clear to the sheet's green at
/// 1x, has a pixel between the two at 4x, and that the rest of the row stays.
fn check_edge_blends(gpu: &GpuDevice, extra: Extra) {
    let single = fading_row_green(gpu, 1, extra);
    let clear = u16::from(*single.iter().min().unwrap());
    let sheet = u16::from(*single.iter().max().unwrap());
    let between = |green: &u8| (clear + 16..sheet.saturating_sub(16)).contains(&u16::from(*green));
    let step = single.windows(2).position(|pair| pair[0].abs_diff(pair[1]) > 64);
    let Some(step) = step.filter(|_| !single.iter().any(between)) else {
        panic!("at 1x the row's green is {single:?}, not one step from the clear to the sheet");
    };
    let multi = fading_row_green(gpu, 4, extra);
    assert!(
        multi.iter().any(between),
        "at 4x the row's green is {multi:?}: nothing between {clear} and {sheet}"
    );
    for (x, (one, four)) in single.iter().zip(&multi).enumerate() {
        let near_edge = x + 1 >= step && x <= step + 2;
        assert!(
            near_edge || one.abs_diff(*four) <= 2,
            "at 4x pixel {x} away from the edge at {step} went from {one} to {four}"
        );
    }
}

#[test]
fn a_deferred_renderer_blends_an_alpha_cutoff_edge_under_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    check_edge_blends(&gpu, NO_EXTRA);
}

#[test]
fn a_forward_renderer_blends_an_alpha_cutoff_edge_under_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    check_edge_blends(&gpu, FORWARD);
}

#[test]
fn a_forward_renderer_with_a_prepass_blends_an_alpha_cutoff_edge_under_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    check_edge_blends(&gpu, ADVANCED_FORWARD);
}
