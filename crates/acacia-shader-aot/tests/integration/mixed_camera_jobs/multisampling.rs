//! Passes beyond the core 3D path drawing the same under multisampling.

use acacia_app::App;
use acacia_gpu::GpuDevice;
use acacia_material::{AdvancedRenderingConfig, AdvancedRenderingPlugin, Material};
use acacia_post::SsrConfig;

use super::{glowing_blue, world_space_pixels, Extra, Pixel};

/// Screen space reflections, which composite over "hdr" after the deferred
/// lighting.
const SSR: Extra = Extra {
    registries: &[(
        "acacia-post/post3d",
        acacia_post::shader_registry::POST3D_VARIANT_SETS,
    )],
    setup: add_ssr,
};

fn add_ssr(app: &mut App) {
    app.add_plugin(AdvancedRenderingPlugin::with_config(
        AdvancedRenderingConfig {
            ssr: Some(SsrConfig::default()),
            ..Default::default()
        },
    ));
}

#[test]
fn screen_space_reflections_composite_the_same_under_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite];
    check_same_under_4x(&gpu, &glowing_blue(), &[], SSR, want);
}

/// Check that the [`world_space_pixels`] with the box drawn in
/// `box_material`, the features `disabled` turned off and what `extra` adds
/// are the same at 4x as at 1x, where they are `want`.
pub(super) fn check_same_under_4x<M: Material + Clone>(
    gpu: &GpuDevice,
    box_material: &M,
    disabled: &[&str],
    extra: Extra,
    want: [Pixel; 3],
) {
    let single = world_space_pixels(gpu, 1, box_material, disabled, extra);
    assert!(
        want.iter().zip(single).all(|(want, got)| want.matches(got)),
        "got {single:?} at 1x, want {want:?}"
    );
    assert_eq!(
        world_space_pixels(gpu, 4, box_material, disabled, extra),
        single
    );
}
