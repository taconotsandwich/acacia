//! A Camera3D drawing after the render target settings change under it.

use acacia_app::SettingsProvider;
use acacia_gpu::GpuDevice;
use acacia_material::Material;
use acacia_render::{RenderPipeline, RenderPipelineSettings, RenderTargetConfig};

use super::{
    fill_green, glowing_blue, pixel, render, unlit_blue, world_space_app, world_space_pixels,
    Pixel, NO_EXTRA,
};

/// The [`world_space_pixels`] of an app built and drawn at 1x whose project
/// settings then turn on 4x multisampling, the way loading or editing the
/// project settings does after the plugins are built.
fn pixels_after_switching_to_4x<M: Material + Clone>(
    gpu: &GpuDevice,
    box_material: &M,
    disabled: &[&str],
) -> [[u8; 4]; 3] {
    let (mut app, target, _) = world_space_app(gpu, 1, box_material.clone(), NO_EXTRA);
    let pipeline = app.world.resource_mut::<RenderPipeline>();
    for &id in disabled {
        pipeline.set_feature_enabled(id, false);
    }
    render(&mut app, &target, gpu);
    let settings = RenderPipelineSettings {
        render_target: RenderTargetConfig {
            sample_count: Some(4),
            ..RenderTargetConfig::default()
        },
        ..RenderPipelineSettings::default()
    };
    let apply = settings.prepare_apply(&app.world).unwrap();
    apply(&mut app.world);
    fill_green(&app, &target, gpu);
    let pixels = render(&mut app, &target, gpu);
    [8, 24, 40].map(|x| pixel(&pixels, x))
}

/// Check that the [`world_space_pixels`] with the box drawn in
/// `box_material` and the features `disabled` turned off are the same after
/// switching to 4x as at 1x, where they are `want`.
fn check_same_after_switching_to_4x<M: Material + Clone>(
    gpu: &GpuDevice,
    box_material: &M,
    disabled: &[&str],
    want: [Pixel; 3],
) {
    let single = world_space_pixels(gpu, 1, box_material, disabled, NO_EXTRA);
    assert!(
        want.iter().zip(single).all(|(want, got)| want.matches(got)),
        "got {single:?} at 1x, want {want:?}"
    );
    assert_eq!(
        pixels_after_switching_to_4x(gpu, box_material, disabled),
        single
    );
}

#[test]
fn a_forward_camera3d_renders_the_same_after_switching_to_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // The forward path, as in the test drawing it at 4x from the start.
    let disabled = [
        "acacia::gbuffer",
        "acacia::deferred_lighting",
        "acacia::shadow_csm",
        "acacia::render2d",
    ];
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::Reddish];
    check_same_after_switching_to_4x(&gpu, &unlit_blue(), &disabled, want);
}

#[test]
fn a_deferred_camera3d_renders_the_same_after_switching_to_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::Reddish];
    check_same_after_switching_to_4x(&gpu, &glowing_blue(), &["acacia::render2d"], want);
}
