use acacia_core::AssetId;
use acacia_ecs::Resource;
use acacia_loader::AssetServer;
use std::collections::HashMap;

use crate::upload::resolvers::key_asset_id;
use crate::{ResolvedUIImage, UIDynamicSourceId, UIImageSource};

/// CPU-readable natural image sizes from the most recently resolved frame.
/// Atlas entries report their source rectangle, dynamic images their latest
/// admitted frame. Borrowed catalog lookups do not allocate or load assets.
#[derive(Default)]
pub struct UIImageMetrics {
    assets: HashMap<String, [f32; 2]>,
    ids: HashMap<AssetId, [f32; 2]>,
    dynamic: HashMap<UIDynamicSourceId, [f32; 2]>,
}
impl Resource for UIImageMetrics {}

impl UIImageMetrics {
    pub fn asset_size(&self, key: &str) -> Option<[f32; 2]> {
        self.assets.get(key).copied()
    }
    pub fn source_size(&self, source: &UIImageSource) -> Option<[f32; 2]> {
        match source {
            UIImageSource::Key(key) => self.asset_size(key),
            UIImageSource::Id(id) => self.ids.get(id).copied(),
            UIImageSource::Dynamic(id) => self.dynamic.get(id).copied(),
        }
    }
    /// Resolve a catalog raster image's natural pixel dimensions from cached
    /// frame metrics or from an already-registered catalog entry in `server`.
    pub fn resolve_asset_size(&self, server: Option<&AssetServer>, key: &str) -> Option<[f32; 2]> {
        if let Some(size) = self.asset_size(key).filter(|size| has_area(*size)) {
            return Some(size);
        }
        let server = server?;
        loaded_texture_size(server, key_asset_id(server, key)?)
    }
    /// Resolve the natural pixel dimensions of the catalog image with asset
    /// id `id`, from cached frame metrics or from a texture `server` already
    /// holds.
    pub fn resolve_id_size(&self, server: Option<&AssetServer>, id: AssetId) -> Option<[f32; 2]> {
        if let Some(size) = self.ids.get(&id).copied().filter(|size| has_area(*size)) {
            return Some(size);
        }
        loaded_texture_size(server?, id)
    }
    /// Replace the frame snapshot, dropping unreferenced or unavailable images.
    /// This accepts renderer results so headless previews can provide the same
    /// natural dimensions without creating GPU resources.
    pub fn replace_resolved(&mut self, images: &HashMap<UIImageSource, ResolvedUIImage>) {
        // Mark entries before filling rather than cloning every retained key.
        self.assets.values_mut().for_each(|size| *size = [0.; 2]);
        self.ids.clear();
        self.dynamic.clear();
        for (source, image) in images {
            let size = image.size_px;
            if size.iter().any(|v| !v.is_finite() || *v <= 0.) {
                continue;
            }
            match source {
                UIImageSource::Key(key) => {
                    if let Some(value) = self.assets.get_mut(key.as_str()) {
                        *value = size;
                    } else {
                        self.assets.insert(key.clone(), size);
                    }
                }
                UIImageSource::Id(id) => {
                    self.ids.insert(*id, size);
                }
                UIImageSource::Dynamic(id) => {
                    self.dynamic.insert(*id, size);
                }
            }
        }
        self.assets.retain(|_, size| size[0] > 0.);
    }
    pub(crate) fn clear(&mut self) {
        self.assets.clear();
        self.ids.clear();
        self.dynamic.clear();
    }
}

fn has_area([width, height]: [f32; 2]) -> bool {
    width.is_finite() && width > 0.0 && height.is_finite() && height > 0.0
}

fn loaded_texture_size(server: &AssetServer, id: AssetId) -> Option<[f32; 2]> {
    let image = server.get_handle::<acacia_image::Texture>(id)?.get()?;
    let size = [image.width() as f32, image.height() as f32];
    (size[0] > 0.0 && size[1] > 0.0).then_some(size)
}

#[cfg(test)]
#[path = "tests/image_metrics/mod.rs"]
mod tests;
