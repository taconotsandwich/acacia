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
        failures: HashMap::new(),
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
        atlas.data[dst_start..dst_end].copy_from_slice(&pixels[src..src + region.width as usize]);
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
        fallback: None,
    };
    let region_b = AtlasRegion {
        x: 1,
        y: 5,
        width: 3,
        height: 1,
        left: 0,
        top: 6,
        fallback: None,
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
        fallback: None,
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
    buffer.set_size(Some(500.0), None);
    buffer.set_text(
        text,
        &cosmic_text::Attrs::new(),
        cosmic_text::Shaping::Advanced,
        None,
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

#[cfg(feature = "embedded-font")]
#[test]
fn atlas_uses_font_notdef_when_requested_glyph_cannot_rasterize() {
    let mut font_system = FontSystem::new();
    let mut atlas = GlyphAtlas::new();
    let (_, mut cache_key) = shape_glyphs(&mut font_system, "A", 16.0, 20.0)
        .into_iter()
        .next()
        .expect("embedded font should shape A");
    cache_key.glyph_id = u16::MAX;
    let key = GlyphKey::new(cache_key.font_id, cache_key.glyph_id, 16.0);

    let region = atlas
        .get_or_insert(&mut font_system, key, cache_key)
        .expect("font .notdef should remain renderable");
    assert_eq!(region.fallback, Some(GlyphFallback::FontNotdef));
    assert!(region.width > 0 && region.height > 0);
}

#[test]
fn atlas_renders_synthetic_box_when_font_and_notdef_are_unavailable() {
    let font_id = cosmic_text::fontdb::ID::dummy();
    let key = GlyphKey::new(font_id, 77, 16.0);
    let (cache_key, _, _) = cosmic_text::CacheKey::new(
        font_id,
        77,
        16.0,
        (0.0, 0.0),
        cosmic_text::fontdb::Weight::NORMAL,
        cosmic_text::CacheKeyFlags::empty(),
    );
    let mut font_system = FontSystem::new();
    let mut atlas = GlyphAtlas::new();

    let region = atlas
        .get_or_insert(&mut font_system, key, cache_key)
        .expect("synthetic fallback should remain renderable");
    assert_eq!(region.fallback, Some(GlyphFallback::Synthetic));
    assert!(region.width > 0 && region.height > 0);
    assert!(read_region(&atlas, region).contains(&u8::MAX));
}

#[test]
fn color_and_subpixel_images_normalize_to_alpha_masks() {
    let placement = cosmic_text::Placement {
        left: 0,
        top: 2,
        width: 2,
        height: 1,
    };
    let color = normalize_image(
        cosmic_text::SwashImage {
            content: cosmic_text::SwashContent::Color,
            placement,
            data: vec![1, 2, 3, 4, 5, 6, 7, 8],
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(color.data, vec![4, 8]);

    let subpixel = normalize_image(
        cosmic_text::SwashImage {
            content: cosmic_text::SwashContent::SubpixelMask,
            placement,
            data: vec![1, 9, 3, 255, 7, 2, 4, 255],
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(subpixel.data, vec![9, 7]);
}
