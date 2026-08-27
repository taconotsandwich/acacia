//! Load a project's imported mesh, material, and animation artifacts into the
//! offscreen render world.
//!
//! An editor-time project has no built runtime catalog, so the `AssetServer`
//! resolves none of its imported assets: `MeshFilter3D.mesh` stays `NotLoaded`
//! forever and `MeshGpuStore::get_or_upload` declines to upload it every frame.
//! Driving more updates cannot fix that, because no load was ever issued.
//!
//! The interactive viewport solves this by reading artifacts straight out of
//! the project's import store and marking the handles loaded
//! (`ViewportRenderer::hydrate_loaded_world_assets`). Offscreen rendering hydrates
//! through the same crate so a screenshot shows what the viewport shows.

use std::path::Path;

use acacia_ecs::World;

#[cfg(feature = "editor-package-acacia-rendering3d")]
use acacia_core::AssetId;

/// Hydrate every imported render asset the loaded world references.
///
/// Returns the number of handles filled. Assets the store cannot serve are left
/// unresolved for [`super::render_preview::inject_placeholder_geometry`] to
/// stand in for.
#[cfg(feature = "editor-package-acacia-rendering3d")]
pub(super) fn hydrate_render_assets_from_project(
    world: &mut World,
    project_root: &Path,
) -> Result<usize, acacia_asset::AssetRegistryError> {
    let store = acacia_asset::ProjectImportStore::open(project_root)?;
    let target = acacia_asset::ImportTarget::default();
    // A missing or unreadable artifact is not fatal here: the frame still
    // renders, with placeholder geometry standing in for whatever stayed
    // unresolved. Reporting it as an error would fail screenshots of worlds
    // that are merely partially imported.
    let resolve =
        |id: AssetId| -> Option<Vec<u8>> { store.read_output(&target, id).ok().flatten() };

    let mut hydrated = acacia_world_hydrate::hydrate_mesh_assets(world, resolve);

    #[cfg(feature = "editor-package-acacia-animation3d")]
    {
        hydrated += acacia_world_hydrate::hydrate_animation_assets(world, resolve);
    }

    hydrated += acacia_world_hydrate::hydrate_material_assets(world, resolve, resolve);
    Ok(hydrated)
}

#[cfg(not(feature = "editor-package-acacia-rendering3d"))]
pub(super) fn hydrate_render_assets_from_project(
    _world: &mut World,
    _project_root: &Path,
) -> Result<usize, acacia_asset::AssetRegistryError> {
    Ok(0)
}
