#[cfg(feature = "editor-package-acacia-ui")]
use crate::viewport_world::hydrate_ui_document_assets;
use crate::viewport_world::{hydrate_material_assets, hydrate_mesh_assets};

#[cfg(feature = "editor-package-acacia-ui")]
use super::assets::read_html_source_from_registry;
use super::assets::{preload_viewport_asset_handles, read_source_from_registry};
use super::ViewportRenderer;

impl ViewportRenderer {
    pub(super) fn hydrate_loaded_world_assets(&mut self) {
        preload_viewport_asset_handles(&self.app.world);

        if let Some(cache) = self.mesh_cache_dir.clone() {
            hydrate_mesh_assets(&mut self.app.world, |id| {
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
}
