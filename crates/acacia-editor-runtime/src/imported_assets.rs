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

use std::cell::RefCell;
use std::path::Path;

use acacia_asset::{FailedLoad, ImportTarget, ProjectImportStore};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::ArtifactReader;

use super::failed_loads::play_failed_load;

/// One package's imported assets, read out of the project's import store into
/// a world drawn outside the World View.
///
/// Linked packages hydrate in `order`, lowest first, and by package name where
/// two share a value. A package's value is the position its assets had before
/// they moved out of the runtime, times ten.
pub struct ImportedAssetHydrator {
    pub package: &'static str,
    pub order: u16,
    /// Fill the handles of `world` that the reader reads an artifact for, and
    /// answer how many it filled. An artifact the reader cannot read, or that
    /// does not decode, stays unresolved.
    pub hydrate: fn(&mut World, &dyn ArtifactReader) -> usize,
    /// Stand in for what stayed unresolved once every package hydrated, so a
    /// screenshot shows the world's structure instead of an empty frame.
    pub stand_in: Option<fn(&mut World)>,
}

/// Hydrate every imported asset the loaded world references, through the
/// linked packages, and note in the world's failed loads those whose
/// artifacts do not decode, for the editor to import them again from source.
pub(super) fn hydrate_from_project(
    world: &mut World,
    project_root: &Path,
) -> Result<(), acacia_asset::AssetRegistryError> {
    let linked = in_order(acacia_editor_protocol::editor_registry().entries::<ImportedAssetHydrator>());
    if linked.is_empty() {
        return Ok(());
    }
    let artifacts = ProjectArtifacts {
        store: ProjectImportStore::open(project_root)?,
        target: ImportTarget::default(),
        undecodable: RefCell::new(Vec::new()),
    };
    for hydrator in linked {
        (hydrator.hydrate)(world, &artifacts);
    }
    let undecodable = artifacts.undecodable.into_inner();
    super::failed_loads::note(world, undecodable.into_iter().map(play_failed_load).collect());
    Ok(())
}

/// The artifacts of one import generation, and the loads among them that did
/// not decode.
struct ProjectArtifacts {
    store: ProjectImportStore,
    target: ImportTarget,
    undecodable: RefCell<Vec<FailedLoad>>,
}

impl ArtifactReader for ProjectArtifacts {
    /// A missing or unreadable artifact is not fatal here: the frame still
    /// renders, with stand-ins for whatever stayed unresolved. Reporting it as
    /// an error would fail screenshots of worlds that are merely partially
    /// imported.
    fn read(&self, id: AssetId) -> Option<Vec<u8>> {
        self.store.read_output(&self.target, id).ok().flatten()
    }

    fn undecodable(&self, id: AssetId, message: String) {
        if let Some(failed) = self.store.failed_load(&self.target, id, message) {
            self.undecodable.borrow_mut().push(failed);
        }
    }
}

/// Let the linked packages stand in for what the import store could not
/// serve. Run it after [`hydrate_from_project`], so a stand-in only ever
/// replaces what stayed unresolved.
pub(super) fn stand_in(world: &mut World) {
    for hydrator in in_order(acacia_editor_protocol::editor_registry().entries::<ImportedAssetHydrator>()) {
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
