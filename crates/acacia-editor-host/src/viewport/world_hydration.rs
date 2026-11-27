use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Arc;

#[cfg(feature = "editor-package-acacia-animation3d")]
use acacia_animation3d::hydrate::{hydrate_animation_assets, refresh_animation_assets};
use acacia_core::AssetId;
use acacia_loader::{AssetEvent, AssetServer};
use acacia_render3d::components::MeshFilter3D;

use crate::viewport_world::{
    clear_direct_hydrated_material_assets, hydrate_material_assets, hydrate_mesh_assets,
    rehydrate_mesh_assets, remove_mesh_assets,
};

use super::ViewportRenderer;
use super::assets::{preload_viewport_asset_handles, read_imported_output};
use crate::viewport_contract::ImportedAssetRefresh;
use acacia_ecs::IncludeInactive;

impl ViewportRenderer {
    pub(super) fn hydrate_loaded_world_assets(&mut self) -> Result<(), String> {
        let import_error = RefCell::new(None);
        clear_direct_hydrated_material_assets(&mut self.app.world);
        preload_viewport_asset_handles(&self.app.world);

        if let Some(store) = self.import_store.clone() {
            hydrate_mesh_assets(&mut self.app.world, |id| {
                imported_output_or_record_error(&store, id, &import_error)
            });
        }

        #[cfg(feature = "editor-package-acacia-animation3d")]
        if let Some(store) = self.import_store.clone() {
            hydrate_animation_assets(&mut self.app.world, |id| {
                imported_output_or_record_error(&store, id, &import_error)
            });
        }

        if let Some(import_store) = self.import_store.clone() {
            let texture_store = import_store.clone();
            hydrate_material_assets(
                &mut self.app.world,
                |id| imported_output_or_record_error(&import_store, id, &import_error),
                |id| imported_output_or_record_error(&texture_store, id, &import_error),
            );
        }
        finish_import_reads(import_error)
    }

    pub fn refresh_imported_assets(
        &mut self,
        changed: &[AssetId],
        removed: &[AssetId],
    ) -> Result<ImportedAssetRefresh, String> {
        self.refresh_import_store_snapshot()?;
        self.forget_tool_meshes(changed, removed);
        let import_error = RefCell::new(None);
        let changed: HashSet<AssetId> = changed.iter().copied().collect();
        let removed: HashSet<AssetId> = removed.iter().copied().collect();
        let mut refreshed = ImportedAssetRefresh::default();

        let mut removed_lod_ids = HashSet::new();
        self.app
            .world
            .for_each_instance::<MeshFilter3D>(IncludeInactive, |_, filter| {
                if removed.contains(&filter.mesh.id()) {
                    removed_lod_ids.extend(filter.lod_meshes.iter().map(|handle| handle.id()));
                }
            });

        if let Some(store) = self.import_store.clone() {
            refreshed.meshes += rehydrate_mesh_assets(&mut self.app.world, &changed, |id| {
                imported_output_or_record_error(&store, id, &import_error)
            });
        }
        refreshed.meshes += remove_mesh_assets(&mut self.app.world, &removed);
        let mut reloaded_lod_ids = HashSet::new();
        self.app
            .world
            .for_each_instance::<MeshFilter3D>(IncludeInactive, |_, filter| {
                if changed.contains(&filter.mesh.id()) {
                    reloaded_lod_ids.extend(filter.lod_meshes.iter().map(|handle| handle.id()));
                }
            });

        #[cfg(feature = "editor-package-acacia-animation3d")]
        if let Some(store) = self.import_store.clone() {
            refresh_animation_assets(&mut self.app.world, &changed, &removed, |id| {
                if removed.contains(&id) {
                    return None;
                }
                imported_output_or_record_error(&store, id, &import_error)
            });
        }

        clear_direct_hydrated_material_assets(&mut self.app.world);

        if let Some(import_store) = self.import_store.clone() {
            let texture_store = import_store.clone();
            refreshed.materials += hydrate_material_assets(
                &mut self.app.world,
                |id| {
                    if removed.contains(&id) {
                        return None;
                    }
                    imported_output_or_record_error(&import_store, id, &import_error)
                },
                |id| {
                    if removed.contains(&id) {
                        return None;
                    }
                    imported_output_or_record_error(&texture_store, id, &import_error)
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
        if !changed.is_empty() || !removed.is_empty() {
            self.invalidate_convergence();
        }
        Ok(refreshed)
    }

    pub(super) fn refresh_import_store_snapshot(&mut self) -> Result<(), String> {
        let Some(import_store) = self.import_store.as_mut() else {
            return Ok(());
        };
        let store = Arc::new(
            acacia_asset::ProjectImportStore::open(&import_store.project_root)
                .map_err(|error| format!("failed to open project import store: {error}"))?,
        );
        let server = self
            .app
            .world
            .get_resource_mut::<AssetServer>()
            .ok_or("viewport asset server is not registered")?;
        acacia_loader::development::mount_project_imports(
            server,
            store.clone(),
            import_store.target.clone(),
        )
        .map_err(|error| format!("failed to mount project imports: {error}"))?;
        import_store.store = store;
        Ok(())
    }
}

fn imported_output_or_record_error(
    store: &super::ViewportImportStore,
    id: AssetId,
    error: &RefCell<Option<String>>,
) -> Option<Vec<u8>> {
    match read_imported_output(store, id) {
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
