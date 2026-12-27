use super::*;
use acacia_editor_host::world_view::plugins;

struct LinkedPackageMarker;

impl acacia_core::Resource for LinkedPackageMarker {}

fn add_linked_package_marker(app: &mut App) {
    app.add_resource(LinkedPackageMarker);
}

const LINKED_PACKAGE: plugins::ViewportWorldPlugins = plugins::ViewportWorldPlugins {
    package: "acacia-linked-test-package",
    order: 0,
    add: add_linked_package_marker,
};

pub(super) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(LINKED_PACKAGE);
}

#[test]
fn a_linked_packages_plugins_reach_the_world_view_app() {
    let app = build_editor_viewport_app_with_gpu(None);
    assert!(
        app.world.get_resource::<LinkedPackageMarker>().is_some(),
        "the World View app must add the plugins of every linked package"
    );
}

#[test]
fn rendering_editor_registers_world_view_factory_without_3d_provider() {
    use acacia_editor_host::world_view::WorldView;
    use acacia_editor_host::world_view::factory::{
        WorldViewFactory, create_headless_world_view, create_world_view_app,
    };

    crate::initialize_editor_registry();
    assert!(
        !crate::viewport::ViewportRenderer::new_without_gpu(24, 18).draws_3d(),
        "a ViewportRenderer without a WorldView3dProvider must report draws_3d() == false"
    );
    let factories = acacia_editor_protocol::editor_registry().entries::<WorldViewFactory>();
    assert_eq!(
        factories.iter().map(|factory| factory.package).collect::<Vec<_>>(),
        vec!["acacia-rendering"],
        "acacia-rendering-editor must register WORLD_VIEW_FACTORY without acacia-rendering3d-editor"
    );
    let view = create_headless_world_view(24, 18);
    assert_eq!((view.width(), view.height()), (24, 18));
    assert!(
        !view.draws_3d(),
        "a World View without a WorldView3dProvider must report draws_3d() == false"
    );
    let app = create_world_view_app();
    let pipeline = app
        .world
        .get_resource::<acacia_render::AcaciaRenderer>()
        .expect("World View app must install AcaciaRenderer without acacia-rendering3d-editor");
    assert!(
        pipeline.validate().is_ok(),
        "a World View pipeline with no 2D or 3D scene producer must satisfy feature validation"
    );
    assert!(
        app.world
            .get_resource::<acacia_render::engine::RhiRenderGraph>()
            .is_some(),
        "World View app must install RenderCorePlugin without acacia-rendering3d-editor"
    );
}
