//! A Camera3D drawing with the rendering path its authored renderer names.

use acacia_app::{App, FrameExecution};
use acacia_gpu::GpuDevice;
use acacia_material::{AdvancedRenderingConfig, AdvancedRenderingPlugin};
use acacia_post::{SsaoConfig, SsrConfig};
use acacia_render::config::{apply_authored_pipeline, FeatureConfig, PipelineConfig};
use acacia_render::RenderPipeline;

use super::decals::decal_pixel;
use super::{glowing_blue, world_space_app, world_space_pixels, Extra, Pixel, NO_EXTRA};

/// The shaders of the screen-space and decal features.
const POST3D: &[(&str, &[acacia_shader::ShaderVariantSet])] = &[(
    "acacia-post/post3d",
    acacia_post::shader_registry::POST3D_VARIANT_SETS,
)];

/// Apply an authored 3D renderer naming `path` and turning on `features`.
fn author(app: &mut App, path: i64, features: &[&str]) {
    let config = PipelineConfig {
        asset_type: Some("AcaciaRendererAsset3D".into()),
        rendering_path: Some(path),
        isometric_angle: None,
        features: features
            .iter()
            .map(|id| FeatureConfig {
                id: (*id).to_string(),
                enabled: true,
                settings: acacia_binary::Table::new(),
            })
            .collect(),
    };
    apply_authored_pipeline(&mut app.world, &config).expect("the authored renderer applies");
    let pipeline = app.world.resource::<RenderPipeline>();
    let on = |id: &str| {
        pipeline
            .feature_info()
            .iter()
            .any(|feature| feature.id == id && feature.enabled)
    };
    assert_eq!(
        on("acacia::gbuffer"),
        path == 2,
        "the G-buffer on path {path}"
    );
}

/// The screen-space and decal features, which read the G-buffer.
fn add_advanced(app: &mut App) {
    app.add_plugin(AdvancedRenderingPlugin::with_config(
        AdvancedRenderingConfig {
            ssao: Some(SsaoConfig::default()),
            ssr: Some(SsrConfig::default()),
            decals: true,
        },
    ));
}

const FORWARD: Extra = Extra {
    registries: &[],
    setup: |app| author(app, 0, &[]),
};

const FORWARD_PLUS: Extra = Extra {
    registries: &[],
    setup: |app| author(app, 1, &["acacia::forward_plus_lighting"]),
};

/// The screen-space and decal features the plugins add.
const ADVANCED: Extra = Extra {
    registries: POST3D,
    setup: add_advanced,
};

const ADVANCED_FORWARD: Extra = Extra {
    registries: POST3D,
    setup: |app| {
        add_advanced(app);
        author(app, 0, &[]);
    },
};

const ADVANCED_DEFERRED: Extra = Extra {
    registries: POST3D,
    setup: |app| {
        add_advanced(app);
        author(app, 2, &[]);
    },
};

/// Author a deferred renderer.
fn deferred(app: &mut App) {
    author(app, 2, &[]);
}

/// Author a deferred renderer, then switch it to the forward path and back,
/// drawing a frame on each path.
fn deferred_then_forward_then_deferred(app: &mut App) {
    author(app, 2, &[]);
    app.run_frame(FrameExecution::UpdateAndRender);
    author(app, 0, &[]);
    app.run_frame(FrameExecution::UpdateAndRender);
    author(app, 2, &[]);
}

const ADVANCED_SWITCHED: Extra = Extra {
    registries: POST3D,
    setup: |app| {
        add_advanced(app);
        deferred_then_forward_then_deferred(app);
    },
};

/// The ids of the features the pipeline of the [`world_space_app`] with
/// what `extra` adds draws a frame with.
fn enabled_ids(gpu: &GpuDevice, extra: Extra) -> Vec<&'static str> {
    let (mut app, _, _) = world_space_app(gpu, 1, glowing_blue(), extra);
    app.run_frame(FrameExecution::UpdateAndRender);
    let pipeline = app.world.resource::<RenderPipeline>();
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
    let disabled = ["acacia::render2d"];
    let want = world_space_pixels(gpu, 1, &glowing_blue(), &disabled, unauthored);
    let looks = [Pixel::Reddish, Pixel::Bluish, Pixel::Reddish];
    assert!(
        looks
            .iter()
            .zip(want)
            .all(|(looks, got)| looks.matches(got)),
        "got {want:?} unauthored, want {looks:?}"
    );
    assert_eq!(
        world_space_pixels(gpu, 1, &glowing_blue(), &disabled, extra),
        want
    );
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
fn a_forward_renderer_draws_without_the_features_that_read_the_g_buffer() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // The emissive box looks the same without them.
    check_same_as(&gpu, ADVANCED_FORWARD, NO_EXTRA);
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
    assert!(
        Pixel::Reddish.matches(want),
        "got {want:?} authored deferred"
    );
    assert_eq!(decal_pixel(&gpu, deferred_then_forward_then_deferred), want);
}
