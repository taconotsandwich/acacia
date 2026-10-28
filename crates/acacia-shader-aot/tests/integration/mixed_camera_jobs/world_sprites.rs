//! A 3D renderer authoring the world sprites pass by its feature asset.

use acacia_app::App;
use acacia_binary::{Table, Value};
use acacia_render::config::{
    apply_authored_pipeline, compile_authored_renderer, RenderFeatureConstructorRegistry,
};
use acacia_render::RenderingPath;

use super::{unlit_blue, world_space_pixels, Extra, Pixel};

/// The feature assets of a forward 3D renderer, in order.
const FEATURES: [&str; 4] = [
    "AcaciaOpaqueFeature",
    "AcaciaWorldSpritesFeature",
    "AcaciaTonemapFeature",
    "AcaciaCompositeFeature",
];

/// Compile a forward 3D renderer naming [`FEATURES`], each feature asset
/// referenced by its type, with the world sprites turned on when
/// `world_sprites` is, and apply it.
fn author(app: &mut App, world_sprites: bool) {
    acacia_post::register_authored_feature_constructors(
        RenderFeatureConstructorRegistry::ensure_in(&mut app.world),
    );
    let mut renderer = Table::new();
    renderer.insert("type".into(), Value::String("AcaciaRendererAsset3D".into()));
    renderer.insert(
        "rendering_path".into(),
        Value::Integer(RenderingPath::Forward as i64),
    );
    renderer.insert(
        "feature_assets".into(),
        Value::Array(
            FEATURES
                .iter()
                .map(|feature| Value::String((*feature).into()))
                .collect(),
        ),
    );
    let config = compile_authored_renderer(&renderer, |reference| {
        let order = FEATURES.iter().position(|feature| *feature == reference);
        let mut feature = Table::new();
        feature.insert("type".into(), Value::String(reference.into()));
        feature.insert("order".into(), Value::Integer(order.unwrap() as i64));
        let enabled = reference != "AcaciaWorldSpritesFeature" || world_sprites;
        feature.insert("enabled".into(), Value::Boolean(enabled));
        Ok(feature)
    })
    .expect("the renderer compiles");
    apply_authored_pipeline(&mut app.world, &config).expect("the authored renderer applies");
}

const WORLD_SPRITES_ON: Extra = Extra {
    registries: &[],
    setup: |app| author(app, true),
};

const WORLD_SPRITES_OFF: Extra = Extra {
    registries: &[],
    setup: |app| author(app, false),
};

#[test]
fn a_3d_renderer_that_turns_world_sprites_off_draws_no_world_sprites() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // Left of the sprite, the box in front of it, then the sprite.
    for (extra, case, want) in [
        (
            WORLD_SPRITES_ON,
            "world sprites on",
            [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite],
        ),
        (
            WORLD_SPRITES_OFF,
            "world sprites off",
            [Pixel::Reddish, Pixel::Bluish, Pixel::Reddish],
        ),
    ] {
        let got = world_space_pixels(&gpu, 1, &unlit_blue(), &[], extra);
        assert!(
            want.iter().zip(got).all(|(want, got)| want.matches(got)),
            "{case}: got {got:?}, want {want:?}"
        );
    }
}
