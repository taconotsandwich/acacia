use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Arc;

use acacia_core::AssetId;
use acacia_loader::AssetEvent;

use super::{ViewportError, ViewportRenderer};
use acacia_editor_host::viewport_contract::ImportedAssetRefresh;
use acacia_editor_host::world_view::extensions::WorldViewImportStore;

impl ViewportRenderer {
    /// Load what the nodes of a world just loaded name, reading every material
    /// again: how many materials were read.
    pub(super) fn hydrate_loaded_world_assets(&mut self) -> Result<usize, ViewportError> {
        if let Some(view) = self.view_3d.as_ref() {
            view.clear_hydrated_materials(&mut self.app.world);
        }
        self.hydrate_named_assets()
    }

    /// Load what edited nodes name and the world has not loaded. The view reads
    /// what an import changed when it is told of the import
    /// ([`Self::refresh_imported_assets`]), so what is loaded is current.
    pub(super) fn load_named_assets(&mut self) -> Result<(), ViewportError> {
        let hydrated_materials = self.hydrate_named_assets()?;
        crate::project_shaders::prepare_world_after_hydration(&mut self.app.world, hydrated_materials)
            .map_err(|err| ViewportError::PrepareWorld(Box::new(err)))
    }

    fn hydrate_named_assets(&mut self) -> Result<usize, ViewportError> {
        let import_error = RefCell::new(None);
        for extension in &self.extensions {
            extension.preload_assets(&self.app.world);
        }

        if let (Some(store), Some(view)) = (self.import_store.clone(), self.view_3d.as_ref()) {
            view.hydrate_meshes(&mut self.app.world, &store, &import_error);
        }

        if let Some(store) = self.import_store.clone() {
            for extension in &self.extensions {
                extension.hydrate_assets(&mut self.app.world, &store, &import_error);
            }
        }

        let mut hydrated_materials = 0;
        if let (Some(store), Some(view)) = (self.import_store.clone(), self.view_3d.as_ref()) {
            hydrated_materials = view.hydrate_materials(&mut self.app.world, &store, &HashSet::new(), &import_error);
        }
        finish_import_reads(import_error)?;
        Ok(hydrated_materials)
    }

    pub fn refresh_imported_assets(
        &mut self,
        changed: &[AssetId],
        removed: &[AssetId],
    ) -> Result<ImportedAssetRefresh, ViewportError> {
        self.refresh_import_store_snapshot()?;
        self.forget_tool_meshes(changed, removed);
        let import_error = RefCell::new(None);
        let changed: HashSet<AssetId> = changed.iter().copied().collect();
        let removed: HashSet<AssetId> = removed.iter().copied().collect();
        let mut refreshed = ImportedAssetRefresh::default();

        let removed_lod_ids = self.mesh_lod_ids(&removed);
        if let (Some(store), Some(view)) = (self.import_store.clone(), self.view_3d.as_ref()) {
            refreshed.meshes += view.rehydrate_meshes(&mut self.app.world, &store, &changed, &import_error);
        }
        if let Some(view) = self.view_3d.as_ref() {
            refreshed.meshes += view.remove_meshes(&mut self.app.world, &removed);
        }
        let reloaded_lod_ids = self.mesh_lod_ids(&changed);

        if let Some(store) = self.import_store.clone() {
            for extension in &self.extensions {
                extension.refresh_assets(&mut self.app.world, &store, &changed, &removed, &import_error);
            }
        }

        if let Some(view) = self.view_3d.as_ref() {
            view.clear_hydrated_materials(&mut self.app.world);
        }

        if let (Some(store), Some(view)) = (self.import_store.clone(), self.view_3d.as_ref()) {
            refreshed.materials += view.hydrate_materials(&mut self.app.world, &store, &removed, &import_error);
        }

        for &id in &changed {
            self.app.world.send_event(AssetEvent::Reloaded { id });
        }
        for id in reloaded_lod_ids {
            if !changed.contains(&id) {
                self.app.world.send_event(AssetEvent::Reloaded { id });
            }
        }
        for &id in &removed {
            self.app.world.send_event(AssetEvent::Removed { id });
        }
        for id in removed_lod_ids {
            if !removed.contains(&id) {
                self.app.world.send_event(AssetEvent::Removed { id });
            }
        }
        finish_import_reads(import_error)?;
        if !changed.is_empty() || !removed.is_empty() {
            self.invalidate_convergence();
        }
        Ok(refreshed)
    }

    /// The level-of-detail meshes of the drawn meshes in `meshes`.
    fn mesh_lod_ids(&self, meshes: &HashSet<AssetId>) -> HashSet<AssetId> {
        self.view_3d
            .as_ref()
            .map_or_else(HashSet::new, |view| view.mesh_lod_ids(&self.app.world, meshes))
    }

    pub(super) fn refresh_import_store_snapshot(&mut self) -> Result<(), ViewportError> {
        let Some((project_root, target)) = self
            .import_store
            .as_ref()
            .map(|store| (store.project_root.clone(), store.target.clone()))
        else {
            return Ok(());
        };
        let store = Arc::new(
            acacia_asset::ProjectImportStore::open(&project_root)
                .map_err(|error| ViewportError::OpenImportStore(Box::new(error)))?,
        );
        crate::project_shaders::mount_world_project_imports(&mut self.app.world, &store, &target)
            .map_err(|error| ViewportError::SyncProjectImports(Box::new(error)))?;
        if let Some(import_store) = self.import_store.as_mut() {
            import_store.store = store;
        }
        Ok(())
    }
}

impl ViewportRenderer {
    /// Keep the loads among the last frame's asset events whose published
    /// output did not decode, for the editor to import them again from source.
    pub(super) fn report_decode_failures(&self) {
        let (Some(store), Some(events)) = (self.import_store.as_ref(), self.app.world.read_events::<AssetEvent>())
        else {
            return;
        };
        store.report_decode_failures(events.iter());
    }

    /// The loads of the World View's imported outputs that did not decode
    /// since the last call.
    pub(super) fn take_failed_loads(&self) -> Vec<acacia_asset::FailedLoad> {
        self.import_store
            .as_ref()
            .map_or_else(Vec::new, WorldViewImportStore::take_failed_loads)
    }
}

fn finish_import_reads(error: RefCell<Option<acacia_asset::AssetRegistryError>>) -> Result<(), ViewportError> {
    match error.into_inner() {
        Some(error) => Err(ViewportError::ReadImportOutput(Box::new(error))),
        None => Ok(()),
    }
}

#[cfg(all(test, feature = "test-support"))]
#[path = "../tests/viewport/world_hydration.rs"]
mod tests;
