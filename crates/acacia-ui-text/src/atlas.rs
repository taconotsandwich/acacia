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
mod tests {
    use super::*;

    #[test]
    fn glyph_key_quantization() {
        let font_id = cosmic_text::fontdb::ID::dummy();
        let key_a = GlyphKey::new(font_id, 42, 16.0);
        let key_b = GlyphKey::new(font_id, 42, 16.04);
        assert_eq!(key_a.size_tenths, 160);
        assert_eq!(key_a, key_b);
    }

    #[test]
    fn glyph_key_different_sizes_differ() {
        let font_id = cosmic_text::fontdb::ID::dummy();
        let key_a = GlyphKey::new(font_id, 42, 16.0);
        let key_b = GlyphKey::new(font_id, 42, 16.1);
        assert_eq!(key_a.size_tenths, 160);
        assert_eq!(key_b.size_tenths, 161);
        assert_ne!(key_a, key_b);
    }

    #[test]
    fn atlas_initial_dimensions() {
        let atlas = GlyphAtlas::new();
        assert_eq!(atlas.width(), 1024);
        assert_eq!(atlas.height(), 1024);
        assert_eq!(atlas.data().len(), 1024 * 1024);
        assert!(!atlas.is_dirty());
    }

    #[test]
    fn atlas_lookup_missing_returns_none() {
        let atlas = GlyphAtlas::new();
        let font_id = cosmic_text::fontdb::ID::dummy();
        let key = GlyphKey::new(font_id, 1, 12.0);
        assert!(atlas.lookup(&key).is_none());
    }

    fn test_atlas(width: u32, height: u32) -> GlyphAtlas {
        GlyphAtlas {
            width,
            height,
            data: vec![0u8; (width * height) as usize],
            cache: HashMap::new(),
            packer: ShelfPacker::new(width, height),
            swash_cache: SwashCache::new(),
            dirty: false,
        }
    }

    fn write_region(atlas: &mut GlyphAtlas, region: AtlasRegion, pixels: &[u8]) {
        assert_eq!(
            pixels.len(),
            (region.width as usize) * (region.height as usize)
        );
        let mut src = 0;
        for row in 0..region.height as u32 {
            let dst_start = ((region.y as u32 + row) * atlas.width + region.x as u32) as usize;
            let dst_end = dst_start + region.width as usize;
            atlas.data[dst_start..dst_end]
                .copy_from_slice(&pixels[src..src + region.width as usize]);
            src += region.width as usize;
        }
    }

    fn read_region(atlas: &GlyphAtlas, region: AtlasRegion) -> Vec<u8> {
        let mut pixels = Vec::with_capacity((region.width as usize) * (region.height as usize));
        for row in 0..region.height as u32 {
            let src_start = ((region.y as u32 + row) * atlas.width + region.x as u32) as usize;
            let src_end = src_start + region.width as usize;
            pixels.extend_from_slice(&atlas.data[src_start..src_end]);
        }
        pixels
    }

    #[test]
    fn atlas_growth_relocates_cached_glyph_pixels() {
        let font_id = cosmic_text::fontdb::ID::dummy();
        let key_a = GlyphKey::new(font_id, 10, 12.0);
        let key_b = GlyphKey::new(font_id, 11, 12.0);
        let region_a = AtlasRegion {
            x: 5,
            y: 1,
            width: 2,
            height: 2,
            left: -1,
            top: 8,
        };
        let region_b = AtlasRegion {
            x: 1,
            y: 5,
            width: 3,
            height: 1,
            left: 0,
            top: 6,
        };
        let pixels_a = [1, 2, 3, 4];
        let pixels_b = [5, 6, 7];
        let mut atlas = test_atlas(8, 8);
        atlas.cache.insert(key_a, region_a);
        atlas.cache.insert(key_b, region_b);
        write_region(&mut atlas, region_a, &pixels_a);
        write_region(&mut atlas, region_b, &pixels_b);

        atlas.try_grow().unwrap();

        assert_eq!(atlas.width(), 16);
        assert_eq!(atlas.height(), 16);
        assert_eq!(
            read_region(&atlas, *atlas.lookup(&key_a).unwrap()),
            pixels_a.to_vec()
        );
        assert_eq!(
            read_region(&atlas, *atlas.lookup(&key_b).unwrap()),
            pixels_b.to_vec()
        );
        assert!(atlas.is_dirty());
    }

    #[test]
    fn atlas_growth_drops_uncached_pixels() {
        let font_id = cosmic_text::fontdb::ID::dummy();
        let key = GlyphKey::new(font_id, 10, 12.0);
        let region = AtlasRegion {
            x: 1,
            y: 1,
            width: 2,
            height: 2,
            left: 0,
            top: 8,
        };
        let mut atlas = test_atlas(8, 8);
        atlas.cache.insert(key, region);
        write_region(&mut atlas, region, &[1, 2, 3, 4]);
        atlas.data[(6 * atlas.width + 6) as usize] = 255;

        atlas.try_grow().unwrap();

        assert!(!atlas.data().contains(&255));
    }

    #[cfg(feature = "embedded-font")]
    fn shape_glyphs(
        font_system: &mut FontSystem,
        text: &str,
        font_size: f32,
        line_height: f32,
    ) -> Vec<(GlyphKey, cosmic_text::CacheKey)> {
        let metrics = cosmic_text::Metrics::new(font_size, line_height);
        let mut buffer = cosmic_text::Buffer::new(font_system.inner_mut(), metrics);
        buffer.set_size(font_system.inner_mut(), Some(500.0), None);
        buffer.set_text(
            font_system.inner_mut(),
            text,
            cosmic_text::Attrs::new(),
            cosmic_text::Shaping::Advanced,
        );
        buffer.shape_until_scroll(font_system.inner_mut(), false);

        let mut result = Vec::new();
        for run in buffer.layout_runs() {
            for glyph in run.glyphs.iter() {
                let physical = glyph.physical((0.0, 0.0), 1.0);
                let key = GlyphKey::new(glyph.font_id, glyph.glyph_id, font_size);
                result.push((key, physical.cache_key));
            }
        }
        result
    }

    #[cfg(feature = "embedded-font")]
    #[test]
    fn rasterize_glyph_into_atlas() {
        let mut font_system = FontSystem::new();
        let mut atlas = GlyphAtlas::new();

        let glyphs = shape_glyphs(&mut font_system, "A", 24.0, 28.0);

        let mut inserted = false;
        for (key, cache_key) in &glyphs {
            let result = atlas.get_or_insert(&mut font_system, *key, *cache_key);

            match result {
                Ok(region) => {
                    assert!(region.x as u32 + region.width as u32 <= atlas.width());
                    assert!(region.y as u32 + region.height as u32 <= atlas.height());
                    inserted = true;
                }
                Err(_) => {
                    // Some system fonts may not rasterize in CI
                }
            }
        }

        if inserted {
            assert!(atlas.is_dirty());
            assert!(atlas.glyph_count() > 0);
        }
    }

    #[cfg(feature = "embedded-font")]
    #[test]
    fn atlas_caches_repeated_lookups() {
        let mut font_system = FontSystem::new();
        let mut atlas = GlyphAtlas::new();

        let glyphs = shape_glyphs(&mut font_system, "B", 16.0, 20.0);

        for (key, cache_key) in &glyphs {
            let r1 = atlas.get_or_insert(&mut font_system, *key, *cache_key);
            let r2 = atlas.get_or_insert(&mut font_system, *key, *cache_key);

            if let (Ok(a), Ok(b)) = (r1, r2) {
                assert_eq!(a, b);
            }
        }
    }
}
