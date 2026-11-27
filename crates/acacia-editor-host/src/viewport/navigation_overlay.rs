use crate::viewport_contract::ViewportViewMode;
use crate::world_view::extensions::{
    WORLD_VIEW_EXTENSIONS, WorldViewExtension, WorldViewExtensionProvider, WorldViewInfo,
    WorldViewSurface,
};
use acacia_ecs::World;

pub(super) fn sync_navigation_overlay_state(world: &mut World, info: WorldViewInfo) {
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
