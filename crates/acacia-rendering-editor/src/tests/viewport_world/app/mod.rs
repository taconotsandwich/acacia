use super::*;
use acacia_editor_host::world_view::plugins;
use acacia_node::NodeComponentRegistry;

struct LinkedPackageMarker;

impl acacia_core::Resource for LinkedPackageMarker {}

fn add_linked_package_marker(app: &mut App) {
    app.add_resource(LinkedPackageMarker);
}

#[linkme::distributed_slice(plugins::VIEWPORT_WORLD_PLUGINS)]
static LINKED_PACKAGE: plugins::ViewportWorldPlugins = plugins::ViewportWorldPlugins {
    package: "acacia-linked-test-package",
    order: 0,
    add: add_linked_package_marker,
};

#[test]
fn a_linked_packages_plugins_reach_the_world_view_app() {
    let app = build_editor_viewport_app_with_gpu(None);
    assert!(
        app.world.get_resource::<LinkedPackageMarker>().is_some(),
        "the World View app must add the plugins of every linked package"
    );
}

#[test]
fn an_unavailable_gpu_preserves_the_headless_authoring_world() {
    let mut app = build_editor_viewport_app_with_gpu(None);
    assert!(app.world.get_resource::<GpuDevice>().is_none());
    assert!(app.world.get_resource::<NodeComponentRegistry>().is_some());
    assert!(app.world.get_resource::<RenderPipeline>().is_some());
    app.update();
    assert!(app.world.get_resource::<GpuDevice>().is_none());
}

#[test]
fn editor_viewport_pipeline_routing_is_split_from_app_bootstrap() {
    let app_src = include_str!("../../../viewport_world/app.rs");
    let pipeline_src = include_str!("../../../viewport_world/pipeline.rs");
    let route_call = format!(
        "{}{}",
        "pipeline::route_editor_viewport_features", "_through_composite,"
    );
    let route_fn = format!(
        "{}{}",
        "route_editor_viewport_features", "_through_composite("
    );

    assert!(
        app_src.contains(&route_call),
        "editor viewport app bootstrap must delegate pipeline rerouting"
    );
    assert!(
        !app_src.contains(&format!("fn {route_fn}")),
        "editor viewport app bootstrap must not own pipeline rerouting"
    );
    assert!(
        pipeline_src.contains(&format!("pub(super) fn {route_fn}")),
        "editor viewport pipeline module must own pipeline rerouting"
    );
    for marker in [
        "remove_pipeline_features",
        "add_tonemap_feature",
        "add_pipeline_features",
        "add_composite_feature",
    ] {
        assert!(
            pipeline_src.contains(marker),
            "editor viewport pipeline module must own `{marker}` routing"
        );
    }
}
