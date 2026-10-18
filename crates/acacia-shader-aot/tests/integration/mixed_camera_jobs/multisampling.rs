//! Passes beyond the core 3D path drawing the same under multisampling.

use acacia_app::App;
use acacia_material::{AdvancedRenderingConfig, AdvancedRenderingPlugin};
use acacia_post::SsrConfig;

use super::{check_same_under_4x, glowing_blue, Extra, Pixel};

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
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::Reddish];
    check_same_under_4x(&gpu, &glowing_blue(), &["acacia::render2d"], SSR, want);
}
