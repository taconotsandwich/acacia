//! What of an image is solid enough to be pointed at.
//!
//! `hit-test-alpha` lets a pointer through the parts of an image that are
//! more transparent than a threshold. The hit test runs on the CPU, long after
//! the pixels went to the GPU, so the alpha it reads is kept here, beside the
//! natural sizes [`crate::UIImageMetrics`] keeps: one byte per cell, built
//! from the decoded texture where the upload already holds it, and only for
//! the images some element asked to be hit-tested that way.
//!
//! Only a catalog image decoded to RGBA8 has an alpha the CPU can read. A
//! block-compressed texture, a key a resolver packs into an atlas of its own
//! and a package's per-frame surface have none here, and an element showing
//! one is hit by its box as it always was.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_ecs::Resource;
use acacia_image::{ImageFormat, Texture};

/// The most cells a mask keeps along either axis. A larger image is
/// downsampled by a whole factor, so a mask never outgrows a quarter of a
/// megabyte however large its image is.
const MAX_CELLS: u32 = 512;

/// The alpha of one image, as the hit test reads it.
#[derive(Debug, PartialEq, Eq)]
pub struct UICoverageMask {
    /// The image's own size in pixels, which is what `object-fit` fits.
    size: [u32; 2],
    /// How many texels along each axis one cell stands for.
    factor: u32,
    /// The mask's size in cells.
    cells: [u32; 2],
    /// Each cell's alpha, row by row: the most opaque texel it stands for,
    /// so a pointer over any texel solid enough to hit still hits however far
    /// the mask was downsampled.
    alpha: Box<[u8]>,
}

impl UICoverageMask {
    /// The mask of `texture`, or `None` when its texels are not ones the CPU
    /// can read.
    pub fn of(texture: &Texture) -> Option<Self> {
        let data = acacia_image::engine::texture_data(texture);
        if acacia_image::engine::texture_format(texture) != ImageFormat::Rgba8
            || data.len() < acacia_image::engine::texture_expected_data_len(texture)
        {
            return None;
        }
        Self::from_rgba8(texture.width(), texture.height(), data)
    }

    /// Build a coverage mask directly from packed RGBA8 pixels.
    pub fn from_rgba8(width: u32, height: u32, data: &[u8]) -> Option<Self> {
        let pixel_count = (width as usize).checked_mul(height as usize)?;
        let byte_len = pixel_count.checked_mul(4)?;
        if width == 0 || height == 0 || data.len() < byte_len {
            return None;
        }
        let factor = width.max(height).div_ceil(MAX_CELLS);
        let cells = [width.div_ceil(factor), height.div_ceil(factor)];
        let mut alpha = vec![0u8; cells[0] as usize * cells[1] as usize];
        let (texels, _) = data.as_chunks::<4>();
        for (index, [_, _, _, texel_alpha]) in texels.iter().take(pixel_count).enumerate() {
            let [x, y] = [index as u32 % width, index as u32 / width];
            let cell = &mut alpha[((y / factor) * cells[0] + x / factor) as usize];
            *cell = (*cell).max(*texel_alpha);
        }
        Some(Self {
            size: [width, height],
            factor,
            cells,
            alpha: alpha.into_boxed_slice(),
        })
    }

    /// The image's own size in pixels.
    pub fn natural_size(&self) -> [f32; 2] {
        [self.size[0] as f32, self.size[1] as f32]
    }

    /// How many texels along each axis one cell of the mask stands for.
    pub fn factor(&self) -> u32 {
        self.factor
    }

    /// The alpha at `uv`, a point over the whole image from `(0, 0)` to
    /// `(1, 1)`. Off the image there is nothing to hit, which is alpha zero.
    pub fn alpha_at(&self, [u, v]: [f32; 2]) -> f32 {
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return 0.0;
        }
        let texel = |unit: f32, size: u32| ((unit * size as f32) as u32).min(size - 1);
        let [x, y] = [texel(u, self.size[0]), texel(v, self.size[1])];
        let cell = (y / self.factor) * self.cells[0] + x / self.factor;
        f32::from(self.alpha[cell as usize]) / 255.0
    }
}

/// Every mask the frame has, as one canvas holds it.
///
/// Each canvas is handed this every frame, so it is shared rather than
/// copied, and each mask is shared again inside it, so a mask built or
/// dropped later copies only the map's pointers.
#[derive(Clone, Debug, Default)]
pub struct UICoverageMasks(Arc<HashMap<String, Arc<UICoverageMask>>>);

impl UICoverageMasks {
    /// The mask of the catalog image `key`, when one has been built.
    pub fn get(&self, key: &str) -> Option<&UICoverageMask> {
        self.0.get(key).map(Arc::as_ref)
    }
}

/// The masks, and which images the frame wants them for.
///
/// Paint says which images some element hit-tests with alpha; the upload
/// builds a mask for each from the texture it decoded, once, and drops a mask
/// nothing wants any more.
#[derive(Debug, Default)]
pub struct UIImageCoverage {
    masks: UICoverageMasks,
    wanted: HashSet<String>,
}
impl Resource for UIImageCoverage {}

impl UIImageCoverage {
    /// Forget which images were wanted, before this frame says again.
    pub fn begin_frame(&mut self) {
        self.wanted.clear();
    }

    /// Ask for the mask of the catalog image `key`.
    pub fn want(&mut self, key: &str) {
        if !self.wanted.contains(key) {
            self.wanted.insert(key.to_owned());
        }
    }

    /// Whether some element wants the mask of `key`.
    pub fn is_wanted(&self, key: &str) -> bool {
        self.wanted.contains(key)
    }

    /// The masks as they stand, for a canvas to hit-test against.
    pub fn masks(&self) -> UICoverageMasks {
        self.masks.clone()
    }

    /// Build the mask of `key` from its decoded `texture`, when it is wanted
    /// and not built yet. A headless preview with no upload calls this the
    /// way the upload does.
    pub fn record(&mut self, key: &str, texture: &Texture) {
        self.insert_mask(key, || UICoverageMask::of(texture));
    }

    /// Build the mask of `key` from RGBA8 pixels, when wanted and not built yet.
    pub fn record_rgba8(&mut self, key: &str, width: u32, height: u32, data: &[u8]) {
        self.insert_mask(key, || UICoverageMask::from_rgba8(width, height, data));
    }

    fn insert_mask(&mut self, key: &str, build: impl FnOnce() -> Option<UICoverageMask>) {
        if !self.is_wanted(key) || self.masks.get(key).is_some() {
            return;
        }
        if let Some(mask) = build() {
            Arc::make_mut(&mut self.masks.0).insert(key.to_owned(), Arc::new(mask));
        }
    }

    /// Drop the masks no element wants any more.
    pub(crate) fn retain_wanted(&mut self) {
        if self.masks.0.keys().all(|key| self.wanted.contains(key)) {
            return;
        }
        let wanted = &self.wanted;
        Arc::make_mut(&mut self.masks.0).retain(|key, _| wanted.contains(key));
    }
}

#[cfg(test)]
#[path = "tests/image_coverage/mod.rs"]
mod tests;
