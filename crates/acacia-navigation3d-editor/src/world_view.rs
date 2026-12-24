//! The 3D navigation plugin the acacia-navigation3d package adds to the World
//! View's app, and the navigation overlay state it keeps in step with the
//! view.

use acacia_app::App;
use acacia_ecs::World;
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_host::world_view::extensions::{
    WorldViewExtension, WorldViewExtensionProvider, WorldViewInfo, WorldViewSurface,
};
use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};
use acacia_navigation3d::NavigationPlugin3D;

fn add_plugin(app: &mut App) {
    app.add_plugin(NavigationPlugin3D);
}

const NAVIGATION3D_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-navigation3d",
    order: 51,
    apply: add_plugin,
});

fn sync_navigation_overlay_state(world: &mut World, info: WorldViewInfo) {
    let enabled = info.navigation_overlay_visible
        && info.surface == WorldViewSurface::Editor
        && info.view_mode == ViewportViewMode::D3;
    if let Some(mut config) = world.get_resource_mut::<acacia_navigation::debug::NavDebugConfig>() {
        config.enabled = enabled;
    }
}

struct NavigationOverlay;

impl WorldViewExtension for NavigationOverlay {
    fn before_update(&mut self, world: &mut World, info: WorldViewInfo) {
        sync_navigation_overlay_state(world, info);
    }

    fn navigation_changed(&mut self, world: &mut World, info: WorldViewInfo) {
        sync_navigation_overlay_state(world, info);
    }
}

const NAVIGATION: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-navigation3d",
    order: 20,
    create: || Box::new(NavigationOverlay),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(NAVIGATION3D_APP);
    registry.add(NAVIGATION);
}

#[cfg(test)]
#[path = "tests/world_view.rs"]
mod tests;
