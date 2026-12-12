//! The 3D animation package's imported clips, skeletons, skins and morph
//! targets, read out of the project's import store into a world drawn outside
//! the World View.

use acacia_ecs::World;
use acacia_editor_runtime::imported_assets::ImportedAssetHydrator;
use acacia_loader::ArtifactReader;

const ANIMATION3D: ImportedAssetHydrator = ImportedAssetHydrator {
    package: "acacia-animation3d",
    order: 20,
    hydrate,
    stand_in: None,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(ANIMATION3D);
}

/// Hydrate the world's imported animation handles, through the same code the
/// World View hydrates with.
fn hydrate(world: &mut World, artifacts: &dyn ArtifactReader) -> usize {
    acacia_animation3d::hydrate::hydrate_animation_assets(world, artifacts)
}
