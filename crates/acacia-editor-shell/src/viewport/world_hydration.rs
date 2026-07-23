use std::cell::RefCell;
use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_loader::AssetEvent;
use acacia_render::components::MeshFilter;

#[cfg(feature = "editor-package-acacia-ui")]
use crate::viewport_world::hydrate_ui_document_assets;
use crate::viewport_world::{
    clear_direct_hydrated_material_assets, hydrate_material_assets, hydrate_mesh_assets,
    rehydrate_mesh_assets, remove_mesh_assets,
};
#[cfg(feature = "editor-package-acacia-animation")]
use crate::viewport_world::{hydrate_animation_assets, refresh_animation_assets};

use super::assets::{preload_viewport_asset_handles, read_imported_output, validate_import_cache};
use super::ViewportRenderer;
use crate::viewport_contract::ImportedAssetRefresh;

impl ViewportRenderer {
    pub(super) fn hydrate_loaded_world_assets(&mut self) -> Result<(), String> {
        if let Some(cache) = &self.import_cache {
            validate_import_cache(cache)
                .map_err(|error| format!("failed to load target import manifest: {error}"))?;
        }
        let import_error = RefCell::new(None);
        clear_direct_hydrated_material_assets(&mut self.app.world);
        preload_viewport_asset_handles(&self.app.world);

        if let Some(cache) = self.import_cache.clone() {
            hydrate_mesh_assets(&mut self.app.world, |id| {
                imported_output_or_record_error(&cache, id, &import_error)
            });
        }

        #[cfg(feature = "editor-package-acacia-animation")]
        if let Some(cache) = self.import_cache.clone() {
            hydrate_animation_assets(&mut self.app.world, |id| {
                imported_output_or_record_error(&cache, id, &import_error)
            });
        }

        #[cfg(feature = "editor-package-acacia-ui")]
        if let Some(cache) = self.import_cache.clone() {
            hydrate_ui_document_assets(&mut self.app.world, |id| {
                imported_output_or_record_error(&cache, id, &import_error)
            });
        }

        if let Some(import_cache) = self.import_cache.clone() {
            let texture_cache = import_cache.clone();
            hydrate_material_assets(
                &mut self.app.world,
                |id| imported_output_or_record_error(&import_cache, id, &import_error),
                |id| imported_output_or_record_error(&texture_cache, id, &import_error),
            );
        }
        finish_import_reads(import_error)
    }

    pub(crate) fn refresh_imported_assets(
        &mut self,
        changed: &[AssetId],
        removed: &[AssetId],
    ) -> Result<ImportedAssetRefresh, String> {
        if let Some(cache) = &self.import_cache {
            validate_import_cache(cache)
                .map_err(|error| format!("failed to load target import manifest: {error}"))?;
        }
        let import_error = RefCell::new(None);
        let changed: HashSet<AssetId> = changed.iter().copied().collect();
        let removed: HashSet<AssetId> = removed.iter().copied().collect();
        let mut refreshed = ImportedAssetRefresh::default();

        let removed_lod_ids: HashSet<AssetId> = self
            .app
            .world
            .iter_all_instances::<MeshFilter>()
            .iter()
            .filter(|(_, filter)| removed.contains(&filter.mesh.id()))
            .flat_map(|(_, filter)| filter.lod_meshes.iter().map(|handle| handle.id()))
            .collect();

        if let Some(cache) = self.import_cache.clone() {
            refreshed.meshes += rehydrate_mesh_assets(&mut self.app.world, &changed, |id| {
                imported_output_or_record_error(&cache, id, &import_error)
            });
        }
        refreshed.meshes += remove_mesh_assets(&mut self.app.world, &removed);
        let reloaded_lod_ids: HashSet<AssetId> = self
            .app
            .world
            .iter_all_instances::<MeshFilter>()
            .iter()
            .filter(|(_, filter)| changed.contains(&filter.mesh.id()))
            .flat_map(|(_, filter)| filter.lod_meshes.iter().map(|handle| handle.id()))
            .collect();

        #[cfg(feature = "editor-package-acacia-animation")]
        if let Some(cache) = self.import_cache.clone() {
            refresh_animation_assets(&mut self.app.world, &changed, &removed, |id| {
                if removed.contains(&id) {
                    return None;
                }
                imported_output_or_record_error(&cache, id, &import_error)
            });
        }

        clear_direct_hydrated_material_assets(&mut self.app.world);

        if let Some(import_cache) = self.import_cache.clone() {
            let texture_cache = import_cache.clone();
            refreshed.materials += hydrate_material_assets(
                &mut self.app.world,
                |id| {
                    if removed.contains(&id) {
                        return None;
                    }
                    imported_output_or_record_error(&import_cache, id, &import_error)
                },
                |id| {
                    if removed.contains(&id) {
                        return None;
                    }
                    imported_output_or_record_error(&texture_cache, id, &import_error)
                },
            );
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
        Ok(refreshed)
    }
}

fn imported_output_or_record_error(
    cache: &super::ViewportImportCache,
    id: AssetId,
    error: &RefCell<Option<String>>,
) -> Option<Vec<u8>> {
    match read_imported_output(cache, id) {
        Ok(output) => output,
        Err(read_error) => {
            error
                .borrow_mut()
                .get_or_insert_with(|| read_error.to_string());
            None
        }
    }
}

fn finish_import_reads(error: RefCell<Option<String>>) -> Result<(), String> {
    match error.into_inner() {
        Some(error) => Err(format!("failed to read target import output: {error}")),
        None => Ok(()),
    }
}
