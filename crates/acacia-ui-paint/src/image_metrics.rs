use std::collections::HashMap;

use acacia_ecs::Resource;

use crate::{ResolvedUiImage, UiDynamicSourceId, UiImageSource};

/// CPU-readable natural image sizes from the most recently resolved frame.
/// Atlas entries report their source rectangle, dynamic images their latest
/// admitted frame. Borrowed catalog lookups do not allocate or load assets.
#[derive(Default)]
pub struct UiImageMetrics {
    assets: HashMap<String, [f32; 2]>,
    dynamic: HashMap<UiDynamicSourceId, [f32; 2]>,
}
impl Resource for UiImageMetrics {}

impl UiImageMetrics {
    pub fn asset_size(&self, key: &str) -> Option<[f32; 2]> {
        self.assets.get(key).copied()
    }
    pub fn source_size(&self, source: &UiImageSource) -> Option<[f32; 2]> {
        match source {
            UiImageSource::Asset(key) => self.asset_size(key),
            UiImageSource::Dynamic(id) => self.dynamic.get(id).copied(),
            UiImageSource::GradientRamps | UiImageSource::Gradient(_) => None,
        }
    }
    /// Replace the frame snapshot, dropping unreferenced or unavailable images.
    /// This accepts renderer results so headless previews can provide the same
    /// natural dimensions without creating GPU resources.
    pub fn replace_resolved(&mut self, images: &HashMap<UiImageSource, ResolvedUiImage>) {
        // Mark entries before filling rather than cloning every retained key.
        self.assets.values_mut().for_each(|size| *size = [0.; 2]);
        self.dynamic.clear();
        for (source, image) in images {
            let size = image.size_px;
            if size.iter().any(|v| !v.is_finite() || *v <= 0.) {
                continue;
            }
            match source {
                UiImageSource::Asset(key) => {
                    if let Some(value) = self.assets.get_mut(key.as_str()) {
                        *value = size;
                    } else {
                        self.assets.insert(key.clone(), size);
                    }
                }
                UiImageSource::Dynamic(id) => {
                    self.dynamic.insert(*id, size);
                }
                UiImageSource::GradientRamps | UiImageSource::Gradient(_) => {}
            }
        }
        self.assets.retain(|_, size| size[0] > 0.);
    }
    pub(crate) fn clear(&mut self) {
        self.assets.clear();
        self.dynamic.clear();
    }
}

#[cfg(test)]
#[path = "tests/image_metrics/mod.rs"]
mod tests;
