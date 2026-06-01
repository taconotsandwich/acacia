//! Integration tests for the `Plugins2D` plugin group.

use acacia::Plugins2D;
use acacia_app::App;
use acacia_core::AssetId;
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_loader::Handle;
use acacia_render::RenderPipeline;
use acacia_sprite::{
    AnimatedSpritePlayer, Camera2D, IsometricSort, ParallaxLayer, ParallaxOffset, SortLayers,
    Sprite, SpriteAnimation, SpriteRenderer2D, YSort,
};

#[test]
fn plugins_2d_registers_without_panic() {
    let mut app = App::new();
    app.add_plugins(Plugins2D);
    // Resources from SpritePlugin should be present.
    assert!(app.world.get_resource::<SortLayers>().is_some());
}

#[test]
fn plugins_2d_default_sort_layers_match_spec() {
    let mut app = App::new();
    app.add_plugins(Plugins2D);
    let layers = app.world.get_resource::<SortLayers>().unwrap();
    assert_eq!(layers.0, vec!["Default".to_string(), "UI".to_string()]);
}

#[test]
fn plugins_2d_registers_all_2d_components() {
    let mut app = App::new();
    app.add_plugins(Plugins2D);
    // Verify spawn-add-fetch round-trip for each 2D component registered by
    // SpritePlugin. If any registration is missing, add_component would fail
    // its precondition.
    let entity = app.world.spawn();
    app.world
        .add_component(entity, LocalTransform2D::identity());
    app.world
        .add_component(entity, GlobalTransform2D::identity());
    app.world.add_component(entity, Camera2D::default());
    app.world.add_component(entity, YSort);
    app.world.add_component(entity, IsometricSort);
    app.world.add_component(entity, ParallaxLayer::default());
    app.world.add_component(entity, ParallaxOffset::default());
    app.world.add_component(
        entity,
        SpriteRenderer2D::new(Handle::<Sprite>::new(AssetId::new())),
    );
    app.world.add_component(
        entity,
        AnimatedSpritePlayer::new(Handle::<SpriteAnimation>::new(AssetId::new())),
    );

    assert!(app
        .world
        .get_component::<LocalTransform2D>(entity)
        .is_some());
    assert!(app.world.get_component::<Camera2D>(entity).is_some());
    assert!(app.world.get_component::<YSort>(entity).is_some());
    assert!(app
        .world
        .get_component::<SpriteRenderer2D>(entity)
        .is_some());
    assert!(app
        .world
        .get_component::<AnimatedSpritePlayer>(entity)
        .is_some());
    assert!(app.world.get_component::<ParallaxOffset>(entity).is_some());
}

#[test]
fn plugins_2d_draws_tilemaps_before_sprites() {
    let mut app = App::new();
    app.add_resource(RenderPipeline::new());
    app.add_plugins(Plugins2D);

    let pipeline = app.world.resource::<RenderPipeline>();
    let features: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    let tilemap = features
        .iter()
        .position(|id| *id == "acacia::tilemap")
        .expect("Plugins2D should register the tilemap render feature");
    let sprite = features
        .iter()
        .position(|id| *id == "acacia::sprite")
        .expect("Plugins2D should register the sprite render feature");

    assert!(
        tilemap < sprite,
        "tilemaps must render before sprites when both target the 2D output; features: {features:?}"
    );
}

#[test]
fn default_plugins_does_not_include_plugins_2d() {
    use acacia_app::DefaultPlugins;
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    // SortLayers is inserted by SpritePlugin only when Plugins2D is added.
    assert!(
        app.world.get_resource::<SortLayers>().is_none(),
        "DefaultPlugins must not include Plugins2D — 2D is explicit opt-in"
    );
}
