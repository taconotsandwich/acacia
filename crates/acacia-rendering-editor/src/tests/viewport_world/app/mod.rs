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
