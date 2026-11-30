use acacia_rendering_editor::viewport_world::app::build_editor_viewport_app;

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn editor_viewport_registers_render2d_authored_constructor() {
    crate::initialize_editor_registry();
    use acacia_render::config::RenderFeatureConstructorRegistry;

    let app = build_editor_viewport_app();
    let registry = app
        .world
        .get_resource::<RenderFeatureConstructorRegistry>()
        .expect("viewport must install the render-feature constructor registry");
    assert!(
        registry.contains("acacia::sprites"),
        "the editor composes SpriteRenderPrepPlugin, so the 2D authored constructor must be \
         registered explicitly for the Game View to apply an authored 2D renderer"
    );
}
