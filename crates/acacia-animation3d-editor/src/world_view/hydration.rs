use acacia_animation3d::hydrate::{hydrate_animation_assets, refresh_animation_assets};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_editor_host::world_view::extensions::{
    WorldViewExtension, WorldViewExtensionProvider, WorldViewImportStore,
};
use std::{cell::RefCell, collections::HashSet};

struct AnimationHydration;

impl WorldViewExtension for AnimationHydration {
    fn hydrate_assets(
        &self,
        world: &mut World,
        store: &WorldViewImportStore,
        error: &RefCell<Option<String>>,
    ) {
        hydrate_animation_assets(world, |id| store.read_or_record(id, error));
    }

    fn refresh_assets(
        &self,
        world: &mut World,
        store: &WorldViewImportStore,
        changed: &HashSet<AssetId>,
        removed: &HashSet<AssetId>,
        error: &RefCell<Option<String>>,
    ) {
        refresh_animation_assets(world, changed, removed, |id| {
            if removed.contains(&id) {
                return None;
            }
            store.read_or_record(id, error)
        });
    }
}

const ANIMATION_HYDRATION: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-animation3d",
    order: 60,
    create: || Box::new(AnimationHydration),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(ANIMATION_HYDRATION);
}
