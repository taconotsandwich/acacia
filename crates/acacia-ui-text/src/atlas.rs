use acacia_ecs::Resource;
use cosmic_text::SwashCache;
use hashbrown::HashMap;

use crate::error::TextError;
use crate::font_system::FontSystem;
use crate::shelf_packer::ShelfPacker;

const INITIAL_SIZE: u32 = 1024;
const MAX_SIZE: u32 = 4096;
const PADDING: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    pub font_id: cosmic_text::fontdb::ID,
    pub glyph_id: u16,
    pub size_tenths: u16,
}

impl GlyphKey {
    pub fn new(font_id: cosmic_text::fontdb::ID, glyph_id: u16, font_size: f32) -> Self {
        Self {
            font_id,
            glyph_id,
            size_tenths: (font_size * 10.0) as u16,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtlasRegion {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub left: i32,
    pub top: i32,
}

pub struct GlyphAtlas {
    width: u32,
    height: u32,
    data: Vec<u8>,
    cache: HashMap<GlyphKey, AtlasRegion>,
    packer: ShelfPacker,
    swash_cache: SwashCache,
    dirty: bool,
}

impl Resource for GlyphAtlas {}

impl GlyphAtlas {
    pub fn new() -> Self {
        let width = INITIAL_SIZE;
        let height = INITIAL_SIZE;
        Self {
            width,
            height,
            data: vec![0u8; (width * height) as usize],
            cache: HashMap::new(),
            packer: ShelfPacker::new(width, height),
            swash_cache: SwashCache::new(),
            dirty: false,
        }
    }

    pub fn get_or_insert(
        &mut self,
        font_system: &mut FontSystem,
        key: GlyphKey,
        cache_key: cosmic_text::CacheKey,
    ) -> Result<AtlasRegion, TextError> {
        if let Some(&region) = self.cache.get(&key) {
            return Ok(region);
        }

        // Use get_image_uncached to get an owned SwashImage, avoiding a
        // borrow conflict with the later &mut self calls (try_grow, blit).
        let image = self
            .swash_cache
            .get_image_uncached(font_system.inner_mut(), cache_key)
            .ok_or(TextError::RasterizeFailed {
                glyph_id: key.glyph_id,
                font_id: key.font_id,
            })?;

        let glyph_w = image.placement.width;
        let glyph_h = image.placement.height;

        if glyph_w == 0 || glyph_h == 0 {
            let region = AtlasRegion {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
                left: 0,
                top: 0,
            };
            self.cache.insert(key, region);
            return Ok(region);
        }

        let padded_w = glyph_w + PADDING;
        let padded_h = glyph_h + PADDING;

        let packed = match self.packer.pack(padded_w, padded_h) {
            Some(p) => p,
            None => {
                self.try_grow()?;
                self.packer
                    .pack(padded_w, padded_h)
                    .ok_or(TextError::AtlasFull {
                        width: self.width,
                        height: self.height,
                    })?
            }
        };

        self.blit_glyph(&image.data, glyph_w, glyph_h, packed.x, packed.y);

        let region = AtlasRegion {
            x: packed.x as u16,
            y: packed.y as u16,
            width: glyph_w as u16,
            height: glyph_h as u16,
            left: image.placement.left,
            top: image.placement.top,
        };
        self.cache.insert(key, region);
        self.dirty = true;

        Ok(region)
    }

    fn blit_glyph(&mut self, src: &[u8], src_w: u32, src_h: u32, dst_x: u32, dst_y: u32) {
        for row in 0..src_h {
            let src_start = (row * src_w) as usize;
            let src_end = src_start + src_w as usize;
            let dst_start = ((dst_y + row) * self.width + dst_x) as usize;
            let dst_end = dst_start + src_w as usize;

            if src_end <= src.len() && dst_end <= self.data.len() {
                self.data[dst_start..dst_end].copy_from_slice(&src[src_start..src_end]);
            }
        }
    }

    fn try_grow(&mut self) -> Result<(), TextError> {
        let new_width = (self.width * 2).min(MAX_SIZE);
        let new_height = (self.height * 2).min(MAX_SIZE);

        if new_width == self.width && new_height == self.height {
            return Err(TextError::AtlasResizeExceeded { max: MAX_SIZE });
        }

        tracing::info!(
            "growing glyph atlas from {}x{} to {}x{}",
            self.width,
            self.height,
            new_width,
            new_height
        );

        let old_width = self.width;

        let mut new_data = vec![0u8; (new_width * new_height) as usize];
        let mut new_cache = HashMap::with_capacity(self.cache.len());
        let mut new_packer = ShelfPacker::new(new_width, new_height);

        for (&key, &region) in self.cache.iter() {
            if region.width == 0 && region.height == 0 {
                new_cache.insert(key, region);
                continue;
            }
            let padded_w = region.width as u32 + PADDING;
            let padded_h = region.height as u32 + PADDING;
            let packed = new_packer
                .pack(padded_w, padded_h)
                .ok_or(TextError::AtlasFull {
                    width: new_width,
                    height: new_height,
                })?;

            for row in 0..region.height as u32 {
                let src_start = ((region.y as u32 + row) * old_width + region.x as u32) as usize;
                let dst_start = ((packed.y + row) * new_width + packed.x) as usize;
                let len = region.width as usize;
                new_data[dst_start..dst_start + len]
                    .copy_from_slice(&self.data[src_start..src_start + len]);
            }

            new_cache.insert(
                key,
                AtlasRegion {
                    x: packed.x as u16,
                    y: packed.y as u16,
                    width: region.width,
                    height: region.height,
                    left: region.left,
                    top: region.top,
                },
            );
        }

        self.width = new_width;
        self.height = new_height;
        self.data = new_data;
        self.cache = new_cache;
        self.packer = new_packer;
        self.dirty = true;
        Ok(())
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn clear_dirty(&mut self) {
        self.dirty = false;
    }

    pub fn lookup(&self, key: &GlyphKey) -> Option<&AtlasRegion> {
        self.cache.get(key)
    }

    pub fn glyph_count(&self) -> usize {
        self.cache.len()
    }
}

impl Default for GlyphAtlas {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/atlas/mod.rs"]
mod tests;
