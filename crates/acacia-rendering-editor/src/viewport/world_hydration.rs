use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Arc;

use acacia_core::AssetId;
use acacia_loader::{AssetEvent, AssetServer};
use acacia_render3d::components::MeshFilter3D;

use crate::viewport_world::{
    clear_direct_hydrated_material_assets, hydrate_material_assets, hydrate_mesh_assets,
    rehydrate_mesh_assets, remove_mesh_assets,
};

use super::ViewportRenderer;
use acacia_ecs::IncludeInactive;
use acacia_editor_host::viewport_contract::ImportedAssetRefresh;

impl ViewportRenderer {
    pub(super) fn hydrate_loaded_world_assets(&mut self) -> Result<(), String> {
        let import_error = RefCell::new(None);
        clear_direct_hydrated_material_assets(&mut self.app.world);
        for extension in &self.extensions {
            extension.preload_assets(&self.app.world);
        }

        if let Some(store) = self.import_store.clone() {
            hydrate_mesh_assets(&mut self.app.world, |id| {
                store.read_or_record(id, &import_error)
            });
        }

        if let Some(store) = self.import_store.clone() {
            for extension in &self.extensions {
                extension.hydrate_assets(&mut self.app.world, &store, &import_error);
            }
        }

        if let Some(import_store) = self.import_store.clone() {
            let texture_store = import_store.clone();
            hydrate_material_assets(
                &mut self.app.world,
                |id| import_store.read_or_record(id, &import_error),
                |id| texture_store.read_or_record(id, &import_error),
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
                store.read_or_record(id, &import_error)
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

        if let Some(store) = self.import_store.clone() {
            for extension in &self.extensions {
                extension.refresh_assets(
                    &mut self.app.world,
                    &store,
                    &changed,
                    &removed,
                    &import_error,
                );
            }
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
                    import_store.read_or_record(id, &import_error)
                },
                |id| {
                    if removed.contains(&id) {
                        return None;
                    }
                    texture_store.read_or_record(id, &import_error)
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

fn finish_import_reads(error: RefCell<Option<String>>) -> Result<(), String> {
    match error.into_inner() {
        Some(error) => Err(format!("failed to read target import output: {error}")),
        None => Ok(()),
    }
}
