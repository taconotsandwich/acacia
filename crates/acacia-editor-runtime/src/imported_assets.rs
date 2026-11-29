//! Load a project's imported artifacts into a world drawn outside the World
//! View: a screenshot's, or a project test's.
//!
//! An editor-time project has no built runtime catalog, so the `AssetServer`
//! resolves none of its imported assets: a handle to one stays `NotLoaded`
//! forever, and driving more updates cannot fix that, because no load was ever
//! issued.
//!
//! The interactive viewport solves this by reading artifacts straight out of
//! the project's import store and marking the handles loaded. Each linked
//! package does the same here for the assets it draws, so a screenshot shows
//! what the viewport shows.

use std::path::Path;

use acacia_core::AssetId;
use acacia_ecs::World;

/// Reads the artifact the project imported for an asset, if the import store
/// can serve it.
pub type ReadArtifact<'a> = dyn Fn(AssetId) -> Option<Vec<u8>> + 'a;

/// One package's imported assets, read out of the project's import store into
/// a world drawn outside the World View.
///
/// Linked packages hydrate in `order`, lowest first, and by package name where
/// two share a value. A package's value is the position its assets had before
/// they moved out of the runtime, times ten.
pub struct ImportedAssetHydrator {
    pub package: &'static str,
    pub order: u16,
    /// Fill the handles of `world` that `resolve` reads an artifact for, and
    /// answer how many it filled. An artifact `resolve` cannot read stays
    /// unresolved.
    pub hydrate: fn(&mut World, &ReadArtifact<'_>) -> usize,
    /// Stand in for what stayed unresolved once every package hydrated, so a
    /// screenshot shows the world's structure instead of an empty frame.
    pub stand_in: Option<fn(&mut World)>,
}

/// Hydrate every imported asset the loaded world references, through the
/// linked packages.
///
/// Returns the number of handles filled.
pub(super) fn hydrate_from_project(
    world: &mut World,
    project_root: &Path,
) -> Result<usize, acacia_asset::AssetRegistryError> {
    let linked =
        in_order(acacia_editor_protocol::editor_registry().entries::<ImportedAssetHydrator>());
    if linked.is_empty() {
        return Ok(0);
    }
    let store = acacia_asset::ProjectImportStore::open(project_root)?;
    let target = acacia_asset::ImportTarget::default();
    // A missing or unreadable artifact is not fatal here: the frame still
    // renders, with stand-ins for whatever stayed unresolved. Reporting it as
    // an error would fail screenshots of worlds that are merely partially
    // imported.
    let resolve =
        |id: AssetId| -> Option<Vec<u8>> { store.read_output(&target, id).ok().flatten() };
    Ok(linked
        .iter()
        .map(|hydrator| (hydrator.hydrate)(world, &resolve))
        .sum())
}

/// Let the linked packages stand in for what the import store could not
/// serve. Run it after [`hydrate_from_project`], so a stand-in only ever
/// replaces what stayed unresolved.
pub(super) fn stand_in(world: &mut World) {
    for hydrator in
        in_order(acacia_editor_protocol::editor_registry().entries::<ImportedAssetHydrator>())
    {
        if let Some(stand_in) = hydrator.stand_in {
            stand_in(world);
        }
    }
}

fn in_order(linked: &[ImportedAssetHydrator]) -> Vec<&ImportedAssetHydrator> {
    let mut linked: Vec<&ImportedAssetHydrator> = linked.iter().collect();
    linked.sort_by_key(|hydrator| (hydrator.order, hydrator.package));
    linked
}
