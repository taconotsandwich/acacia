//! The 3D navigation plugin the acacia-navigation3d package adds to the World
//! View's app, and the navigation overlay state it keeps in step with the
//! view.

use acacia_app::App;
use acacia_ecs::World;
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_host::world_view::extensions::{
    WORLD_VIEW_EXTENSIONS, WorldViewExtension, WorldViewExtensionProvider, WorldViewInfo,
    WorldViewSurface,
};
use acacia_editor_host::world_view::stages::{WORLD_VIEW_APP_STAGES, WorldViewStage};
use acacia_navigation3d::NavigationPlugin3D;

fn add_plugin(app: &mut App) {
    app.add_plugin(NavigationPlugin3D);
}

#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static NAVIGATION3D_APP: WorldViewStage = WorldViewStage {
    package: "acacia-navigation3d",
    order: 51,
    apply: add_plugin,
};

fn sync_navigation_overlay_state(world: &mut World, info: WorldViewInfo) {
    let enabled = info.navigation_overlay_visible
        && info.surface == WorldViewSurface::Editor
        && info.view_mode == ViewportViewMode::D3;
    if let Some(config) = world.get_resource_mut::<acacia_navigation::debug::NavDebugConfig>() {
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

#[linkme::distributed_slice(WORLD_VIEW_EXTENSIONS)]
static NAVIGATION: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-navigation3d",
    order: 20,
    create: || Box::new(NavigationOverlay),
};

#[cfg(test)]
#[path = "tests/world_view.rs"]
mod tests;
