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

#[cfg(feature = "editor-package-acacia-ui")]
use super::assets::read_html_source_from_registry;
use super::assets::{preload_viewport_asset_handles, read_source_from_registry};
use super::ViewportRenderer;
use crate::viewport_contract::ImportedAssetRefresh;

impl ViewportRenderer {
    pub(super) fn hydrate_loaded_world_assets(&mut self) {
        clear_direct_hydrated_material_assets(&mut self.app.world);
        preload_viewport_asset_handles(&self.app.world);

        if let Some(cache) = self.mesh_cache_dir.clone() {
            hydrate_mesh_assets(&mut self.app.world, |id| {
                std::fs::read(cache.join(format!("{id}.bin"))).ok()
            });
        }

        #[cfg(feature = "editor-package-acacia-animation")]
        if let Some(cache) = self.mesh_cache_dir.clone() {
            hydrate_animation_assets(&mut self.app.world, |id| {
                std::fs::read(cache.join(format!("{id}.bin"))).ok()
            });
        }

        #[cfg(feature = "editor-package-acacia-ui")]
        if let Some(root) = self.project_root.clone() {
            hydrate_ui_document_assets(&mut self.app.world, |id| {
                read_html_source_from_registry(&root, id)
            });
        }

        // Materials never reach the viewport through the runtime catalog (a
        // fresh project has none), so resolve their bytes directly: the import
        // cache first, then the source file named by `assets.registry`.
        let material_cache = self.mesh_cache_dir.clone();
        let material_root = self.project_root.clone();
        if material_cache.is_some() || material_root.is_some() {
            let texture_cache = material_cache.clone();
            let texture_root = material_root.clone();
            hydrate_material_assets(
                &mut self.app.world,
                |id| {
                    if let Some(cache) = material_cache.as_ref() {
                        if let Ok(bytes) = std::fs::read(cache.join(format!("{id}.bin"))) {
                            return Some(bytes);
                        }
                    }
                    material_root
                        .as_ref()
                        .and_then(|root| read_source_from_registry(root, id))
                },
                // Texture import-cache files use the `.tex` extension (ATEX
                // container); fall back to `.bin`, then the source image named
                // by `assets.registry`. `ImageLoader` decodes ATEX and raw
                // source formats alike, so a single decode path covers both.
                |id| {
                    if let Some(cache) = texture_cache.as_ref() {
                        if let Ok(bytes) = std::fs::read(cache.join(format!("{id}.tex"))) {
                            return Some(bytes);
                        }
                        if let Ok(bytes) = std::fs::read(cache.join(format!("{id}.bin"))) {
                            return Some(bytes);
                        }
                    }
                    texture_root
                        .as_ref()
                        .and_then(|root| read_source_from_registry(root, id))
                },
            );
        }
    }

    pub(crate) fn refresh_imported_assets(
        &mut self,
        changed: &[AssetId],
        removed: &[AssetId],
    ) -> ImportedAssetRefresh {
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

        if let Some(cache) = self.mesh_cache_dir.clone() {
            refreshed.meshes += rehydrate_mesh_assets(&mut self.app.world, &changed, |id| {
                std::fs::read(cache.join(format!("{id}.bin"))).ok()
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
        if let Some(cache) = self.mesh_cache_dir.clone() {
            refresh_animation_assets(&mut self.app.world, &changed, &removed, |id| {
                if removed.contains(&id) {
                    return None;
                }
                std::fs::read(cache.join(format!("{id}.bin"))).ok()
            });
        }

        clear_direct_hydrated_material_assets(&mut self.app.world);

        let material_cache = self.mesh_cache_dir.clone();
        let material_root = self.project_root.clone();
        if material_cache.is_some() || material_root.is_some() {
            let texture_cache = material_cache.clone();
            let texture_root = material_root.clone();
            refreshed.materials += hydrate_material_assets(
                &mut self.app.world,
                |id| {
                    if removed.contains(&id) {
                        return None;
                    }
                    if let Some(cache) = material_cache.as_ref() {
                        if let Ok(bytes) = std::fs::read(cache.join(format!("{id}.bin"))) {
                            return Some(bytes);
                        }
                    }
                    material_root
                        .as_ref()
                        .and_then(|root| read_source_from_registry(root, id))
                },
                |id| {
                    if removed.contains(&id) {
                        return None;
                    }
                    if let Some(cache) = texture_cache.as_ref() {
                        if let Ok(bytes) = std::fs::read(cache.join(format!("{id}.tex"))) {
                            return Some(bytes);
                        }
                        if let Ok(bytes) = std::fs::read(cache.join(format!("{id}.bin"))) {
                            return Some(bytes);
                        }
                    }
                    texture_root
                        .as_ref()
                        .and_then(|root| read_source_from_registry(root, id))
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
        refreshed
    }
}
