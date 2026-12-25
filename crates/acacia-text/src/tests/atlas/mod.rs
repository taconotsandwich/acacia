use super::*;
mod frame_end;
mod notdef;
#[cfg(feature = "embedded-font")]
mod raster;
mod sdf;
mod stroke;

/// A key for a glyph of a face that is drawn upright and not instanced to a
/// weight, which every test here that is not about those inputs wants.
fn upright(font_id: cosmic_text::fontdb::ID, glyph_id: u16, font_size: f32, target_scale: f32) -> GlyphKey {
    GlyphKey::new(
        font_id,
        glyph_id,
        font_size,
        target_scale,
        cosmic_text::fontdb::Weight::NORMAL,
        cosmic_text::CacheKeyFlags::empty(),
    )
}

#[test]
fn a_synthesized_slant_does_not_share_the_upright_entry() {
    let font_id = cosmic_text::fontdb::ID::dummy();
    let upright_key = upright(font_id, 42, 16.0, 1.0);
    let slanted = GlyphKey::new(
        font_id,
        42,
        16.0,
        1.0,
        cosmic_text::fontdb::Weight::NORMAL,
        cosmic_text::CacheKeyFlags::FAKE_ITALIC,
    );
    assert_ne!(upright_key, slanted);
}

#[test]
fn a_weight_a_variable_face_is_instanced_to_is_its_own_entry() {
    let font_id = cosmic_text::fontdb::ID::dummy();
    let regular = upright(font_id, 42, 16.0, 1.0);
    let bold = GlyphKey::new(
        font_id,
        42,
        16.0,
        1.0,
        cosmic_text::fontdb::Weight::BOLD,
        cosmic_text::CacheKeyFlags::empty(),
    );
    assert_ne!(regular, bold);
}

#[test]
fn glyph_key_quantization() {
    let font_id = cosmic_text::fontdb::ID::dummy();
    let key_a = upright(font_id, 42, 16.0, 1.0);
    let key_b = upright(font_id, 42, 16.04, 1.0);
    assert_eq!(key_a.raster_size_tenths, 160);
    assert_eq!(key_a, key_b);
}

#[test]
fn glyph_key_different_sizes_differ() {
    let font_id = cosmic_text::fontdb::ID::dummy();
    let key_a = upright(font_id, 42, 16.0, 1.0);
    let key_b = upright(font_id, 42, 16.1, 1.0);
    assert_eq!(key_a.raster_size_tenths, 160);
    assert_eq!(key_b.raster_size_tenths, 161);
    assert_ne!(key_a, key_b);
}

/// The key names a physical bitmap, so one authored `font-size` on a 1x and a
/// 2x window is two entries -- and a 2x 16px glyph is the same bitmap as a 1x
/// 32px one, which is exactly what makes it sharp.
#[test]
fn glyph_key_separates_target_scales_by_physical_raster_size() {
    let font_id = cosmic_text::fontdb::ID::dummy();
    let unscaled = upright(font_id, 42, 16.0, 1.0);
    let retina = upright(font_id, 42, 16.0, 2.0);

    assert_ne!(
        unscaled, retina,
        "the same font size at two display scales must not share one bitmap"
    );
    assert_eq!(unscaled.raster_size(), 16.0);
    assert_eq!(retina.raster_size(), 32.0);
    assert_eq!(retina, upright(font_id, 42, 32.0, 1.0));
    assert_eq!(
        upright(font_id, 42, 16.0, 1.5).raster_size(),
        24.0,
        "fractional display scales are quantized like any other raster size"
    );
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
    let key = upright(font_id, 1, 12.0, 1.0);
    assert!(atlas.lookup(&key).is_none());
}

fn write_region(atlas: &mut GlyphAtlas, region: AtlasRegion, pixels: &[u8]) {
    assert_eq!(pixels.len(), (region.width as usize) * (region.height as usize));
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
    let key_a = upright(font_id, 10, 12.0, 1.0);
    let key_b = upright(font_id, 11, 12.0, 1.0);
    let region_a = AtlasRegion {
        x: 5,
        y: 1,
        width: 2,
        height: 2,
        left: -1,
        top: 8,
        raster_size: 12.0,
        sdf_px_range: 0.0,
        fallback: None,
    };
    let region_b = AtlasRegion {
        x: 1,
        y: 5,
        width: 3,
        height: 1,
        left: 0,
        top: 6,
        raster_size: 12.0,
        sdf_px_range: 0.0,
        fallback: None,
    };
    let pixels_a = [1, 2, 3, 4];
    let pixels_b = [5, 6, 7];
    let mut atlas = GlyphAtlas::sized(8, MAX_SIZE);
    atlas.cache.insert(key_a, region_a);
    atlas.cache.insert(key_b, region_b);
    write_region(&mut atlas, region_a, &pixels_a);
    write_region(&mut atlas, region_b, &pixels_b);

    atlas.try_grow().unwrap();

    assert_eq!(atlas.width(), 16);
    assert_eq!(atlas.height(), 16);
    assert_eq!(read_region(&atlas, *atlas.lookup(&key_a).unwrap()), pixels_a.to_vec());
    assert_eq!(read_region(&atlas, *atlas.lookup(&key_b).unwrap()), pixels_b.to_vec());
    assert!(atlas.is_dirty());
}

#[test]
fn atlas_growth_drops_uncached_pixels() {
    let font_id = cosmic_text::fontdb::ID::dummy();
    let key = upright(font_id, 10, 12.0, 1.0);
    let region = AtlasRegion {
        x: 1,
        y: 1,
        width: 2,
        height: 2,
        left: 0,
        top: 8,
        raster_size: 12.0,
        sdf_px_range: 0.0,
        fallback: None,
    };
    let mut atlas = GlyphAtlas::sized(8, MAX_SIZE);
    atlas.cache.insert(key, region);
    write_region(&mut atlas, region, &[1, 2, 3, 4]);
    atlas.data[(6 * atlas.width + 6) as usize] = 255;

    atlas.try_grow().unwrap();

    assert!(!atlas.data().contains(&255));
}

#[test]
fn atlas_insert_and_growth_preserve_transparent_gutters_and_glyph_metrics() {
    fn assert_gutter(atlas: &GlyphAtlas, region: AtlasRegion) {
        let x = u32::from(region.x);
        let y = u32::from(region.y);
        let right = x + u32::from(region.width);
        let bottom = y + u32::from(region.height);
        assert!(x > 0 && y > 0 && right < atlas.width() && bottom < atlas.height());
        for row in y - 1..=bottom {
            for column in x - 1..=right {
                if row == y - 1 || row == bottom || column == x - 1 || column == right {
                    assert_eq!(atlas.data()[(row * atlas.width() + column) as usize], 0);
                }
            }
        }
    }

    let font_id = cosmic_text::fontdb::ID::dummy();
    let key = upright(font_id, 77, 16.0, 1.0);
    let (cache_key, _, _) = cosmic_text::CacheKey::new(
        font_id,
        77,
        16.0,
        (0.0, 0.0),
        cosmic_text::fontdb::Weight::NORMAL,
        cosmic_text::CacheKeyFlags::empty(),
    );
    let mut fonts = FontSystem::new();
    let mut atlas = GlyphAtlas::sized(32, MAX_SIZE);
    let original = atlas.get_or_insert(&mut fonts, key, cache_key).unwrap();
    let pixels = read_region(&atlas, original);
    assert_eq!(pixels[0], 255, "the fallback outline touches its bitmap edge");
    assert_gutter(&atlas, original);
    assert_eq!(atlas.placement_revision(), 0);

    atlas.try_grow().unwrap();

    let moved = *atlas.lookup(&key).unwrap();
    assert_gutter(&atlas, moved);
    assert_eq!(read_region(&atlas, moved), pixels);
    assert_eq!(
        (moved.width, moved.height, moved.left, moved.top),
        (original.width, original.height, original.left, original.top)
    );
    assert_eq!(atlas.placement_revision(), 1);
}

#[cfg(feature = "embedded-font")]
fn shape(font_system: &mut FontSystem, text: &str, font_size: f32, line_height: f32) -> crate::shaped_text::ShapedText {
    let mut shaper = crate::shaper::TextShaper::new(font_system, font_size, line_height);
    let prepared = crate::prepared_text::PreparedText::verbatim(text);
    shaper.shape(font_system, &prepared, crate::shaper::TextAttributes::default(), 500.0)
}

#[cfg(feature = "embedded-font")]
fn shape_glyphs(
    font_system: &mut FontSystem,
    text: &str,
    font_size: f32,
    line_height: f32,
) -> Vec<crate::shaped_text::ShapedGlyph> {
    shape(font_system, text, font_size, line_height)
        .lines
        .into_iter()
        .flat_map(|line| line.glyphs)
        .collect()
}

#[cfg(feature = "embedded-font")]
#[test]
fn rasterize_glyph_into_atlas() {
    let mut font_system = FontSystem::new();
    let mut atlas = GlyphAtlas::new();

    let glyphs = shape_glyphs(&mut font_system, "A", 24.0, 28.0);

    let mut inserted = false;
    for glyph in &glyphs {
        let (key, cache_key) = glyph.raster_keys(1.0);
        let result = atlas.get_or_insert(&mut font_system, key, cache_key);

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

    for glyph in &glyphs {
        let (key, cache_key) = glyph.raster_keys(1.0);
        let r1 = atlas.get_or_insert(&mut font_system, key, cache_key);
        let r2 = atlas.get_or_insert(&mut font_system, key, cache_key);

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
    let mut glyph = shape_glyphs(&mut font_system, "A", 16.0, 20.0)
        .into_iter()
        .next()
        .expect("embedded font should shape A");
    glyph.glyph_id = u16::MAX;
    let (key, cache_key) = glyph.raster_keys(1.0);

    let region = atlas
        .get_or_insert(&mut font_system, key, cache_key)
        .expect("font .notdef should remain renderable");
    assert_eq!(region.fallback, Some(GlyphFallback::FontNotdef));
    assert!(region.width > 0 && region.height > 0);
}

#[test]
fn atlas_renders_synthetic_box_when_font_and_notdef_are_unavailable() {
    let font_id = cosmic_text::fontdb::ID::dummy();
    let key = upright(font_id, 77, 16.0, 1.0);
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
    let pixels = read_region(&atlas, region);
    assert!(pixels.contains(&u8::MAX));
    // A box, closed on every side and empty inside, not a bracket.
    let (w, h) = (region.width as usize, region.height as usize);
    for x in 0..w {
        assert_eq!(
            (pixels[x], pixels[(h - 1) * w + x]),
            (u8::MAX, u8::MAX),
            "top and bottom at {x}"
        );
    }
    for y in 0..h {
        assert_eq!(
            (pixels[y * w], pixels[y * w + w - 1]),
            (u8::MAX, u8::MAX),
            "left and right at {y}"
        );
    }
    assert_eq!(pixels[(h / 2) * w + w / 2], 0, "the box is empty inside");
}

/// A 2x window rasterizes authored 16px text at 32 physical pixels: the bitmap
/// and its bearings really are twice the size, and each physical size keeps its
/// own atlas entry so a mixed-scale frame cannot hand one to the other.
#[cfg(feature = "embedded-font")]
#[test]
fn rasterizing_at_target_scale_produces_a_physically_larger_bitmap() {
    let mut font_system = FontSystem::new();
    let mut atlas = GlyphAtlas::new();
    let glyph = shape_glyphs(&mut font_system, "A", 16.0, 20.0)
        .into_iter()
        .next()
        .expect("embedded font should shape A");

    let (unscaled_key, unscaled_cache_key) = glyph.raster_keys(1.0);
    let (retina_key, retina_cache_key) = glyph.raster_keys(2.0);
    let unscaled = atlas
        .get_or_insert(&mut font_system, unscaled_key, unscaled_cache_key)
        .expect("1x raster");
    let retina = atlas
        .get_or_insert(&mut font_system, retina_key, retina_cache_key)
        .expect("2x raster");

    assert_eq!(
        atlas.glyph_count(),
        2,
        "each physical raster size keeps its own atlas entry"
    );
    assert!(
        f32::from(retina.width) >= f32::from(unscaled.width) * 1.8
            && f32::from(retina.height) >= f32::from(unscaled.height) * 1.8,
        "a 2x raster of 16px text must be about twice the 1x bitmap, \
         got {}x{} against {}x{}",
        retina.width,
        retina.height,
        unscaled.width,
        unscaled.height
    );
    assert!(
        retina.top >= unscaled.top * 2 - 1,
        "bearings are physical too: {} against {}",
        retina.top,
        unscaled.top
    );
    assert!(
        f32::from(retina.width) > glyph.advance_width * 1.5,
        "the physical bitmap outgrows the logical advance it is painted over"
    );
    assert_eq!(
        glyph.font_size, 16.0,
        "rasterizing at a target scale leaves the shaped font size logical"
    );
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
        16.0,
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
        16.0,
        None,
    )
    .unwrap();
    assert_eq!(subpixel.data, vec![9, 7]);
}

/// The ink `text` set at `font_size` and `weight` leaves in the atlas, the
/// width of its bitmap, and the advance it shaped to.
fn measure_ink(
    font_system: &mut FontSystem,
    atlas: &mut GlyphAtlas,
    text: &str,
    family: Option<&str>,
    font_size: f32,
    weight: u16,
) -> (u32, u16, f32) {
    let mut shaper = crate::shaper::TextShaper::new(font_system, font_size, font_size * 1.25);
    let prepared = crate::prepared_text::PreparedText::verbatim(text);
    let attributes = crate::shaper::TextAttributes {
        family,
        weight: Some(weight),
        ..Default::default()
    };
    let shaped = shaper.shape(font_system, &prepared, attributes, 500.0);
    let glyph = &shaped.lines[0].glyphs[0];
    let (key, cache_key) = glyph.raster_keys(1.0);
    let region = atlas
        .get_or_insert(font_system, key, cache_key)
        .expect("font rasterizes glyph");
    let ink = read_region(atlas, region).iter().map(|&alpha| u32::from(alpha)).sum();
    (ink, region.width, glyph.advance_width)
}

/// The ink an H set at `weight` leaves in the atlas, the width of its bitmap,
/// and the advance it shaped to.
#[cfg(feature = "embedded-font")]
fn ink_at_weight(weight: u16) -> (u32, u16, f32) {
    let mut font_system = FontSystem::new();
    let mut atlas = GlyphAtlas::new();
    measure_ink(&mut font_system, &mut atlas, "H", None, 16.0, weight)
}

/// The only face is a static regular, so bold is synthesized from it the way a
/// toolkit synthesizes it: the stems thicken and the advance grows once.
#[cfg(feature = "embedded-font")]
#[test]
fn bold_asked_of_a_regular_face_is_drawn_emboldened() {
    let (regular, regular_width, regular_advance) = ink_at_weight(400);
    let (medium, _, _) = ink_at_weight(500);
    let (bold, bold_width, bold_advance) = ink_at_weight(700);
    assert_eq!(medium, regular, "a weight below bold draws the regular face");
    assert!(
        bold as f32 >= regular as f32 * 1.15,
        "bold lays down more ink than regular: {bold} against {regular}"
    );
    assert!(bold_width >= regular_width, "emboldening never narrows a glyph");
    assert!((bold_advance - regular_advance - 16.0 / 24.0).abs() < 0.001);
}

#[test]
fn edt_matches_exact_euclidean_distances() {
    let w = 9usize;
    let h = 7usize;
    let mut grid = vec![false; w * h];
    for y in 2..=4 {
        for x in 3..=6 {
            grid[y * w + x] = true;
        }
    }
    let dist_to_true = crate::atlas::sdf::edt_2d(&grid, w, h, true);
    for y in 0..h {
        for x in 0..w {
            let expected = (0..h)
                .flat_map(|sy| (0..w).map(move |sx| (sx, sy)))
                .filter(|&(sx, sy)| grid[sy * w + sx])
                .map(|(sx, sy)| {
                    let dx = x as f32 - sx as f32;
                    let dy = y as f32 - sy as f32;
                    dx * dx + dy * dy
                })
                .fold(f32::MAX, f32::min);
            assert!(
                (dist_to_true[y * w + x] - expected).abs() < 1e-4,
                "at ({x}, {y}) expected {expected}, got {}",
                dist_to_true[y * w + x]
            );
        }
    }
}

#[cfg(feature = "embedded-font")]
#[test]
fn sdf_glyph_generates_single_channel_distance_field_and_shares_canonical_cache() {
    let mut font_system = FontSystem::new();
    let mut atlas = GlyphAtlas::new();
    let shaped_small = shape(&mut font_system, "O", 16.0, 20.0);
    let shaped_large = shape(&mut font_system, "O", 48.0, 56.0);
    let g_small = &shaped_small.lines[0].glyphs[0];
    let g_large = &shaped_large.lines[0].glyphs[0];

    let (sdf_key_small, sdf_cache_small) = g_small.raster_keys_with_mode(1.0, crate::GlyphRasterMode::Sdf);
    let (sdf_key_large, _) = g_large.raster_keys_with_mode(2.0, crate::GlyphRasterMode::Sdf);
    assert_eq!(sdf_key_small, sdf_key_large);
    assert_eq!(sdf_key_small.raster_mode, crate::GlyphRasterMode::Sdf);

    let region = atlas
        .get_or_insert(&mut font_system, sdf_key_small, sdf_cache_small)
        .expect("embedded font builds SDF glyph");
    assert_eq!(region.sdf_px_range, crate::atlas::SDF_PX_RANGE);
    assert_eq!(region.raster_size, crate::atlas::SDF_CANONICAL_RASTER_SIZE);
    assert_eq!(atlas.glyph_count(), 1);

    let pixels = read_region(&atlas, region);
    let w = region.width as usize;
    let h = region.height as usize;
    let min_border = (0..w)
        .map(|x| pixels[x].max(pixels[(h - 1) * w + x]))
        .chain((0..h).map(|y| pixels[y * w].max(pixels[y * w + w - 1])))
        .max()
        .unwrap_or(255);
    assert_eq!(min_border, 0, "outer SDF spread border decays cleanly to zero");
    let has_edge = pixels.iter().any(|&v| (96..=160).contains(&v));
    let max_val = *pixels.iter().max().unwrap();
    // At 64px JetBrainsMono's 'O' stroke half-width is ~2.7 texels -> ~183/255.
    assert!(
        has_edge && max_val > 160,
        "SDF encodes contour edge and interior: max={max_val}"
    );

    let (bitmap_key, bitmap_cache) = g_small.raster_keys_with_mode(1.0, crate::GlyphRasterMode::Smooth);
    assert_ne!(bitmap_key, sdf_key_small);
    let bitmap_region = atlas
        .get_or_insert(&mut font_system, bitmap_key, bitmap_cache)
        .expect("embedded font builds bitmap glyph");
    assert_eq!(bitmap_region.sdf_px_range, 0.0);
    assert_eq!(atlas.glyph_count(), 2);

    let solid = shape(&mut font_system, "\u{2588}", 16.0, 20.0);
    let (solid_key, solid_cache) = solid.lines[0].glyphs[0].raster_keys_with_mode(1.0, crate::GlyphRasterMode::Sdf);
    let solid_region = atlas
        .get_or_insert(&mut font_system, solid_key, solid_cache)
        .expect("embedded font builds full-block SDF glyph");
    let solid_max = *read_region(&atlas, solid_region).iter().max().unwrap();
    assert_eq!(solid_max, u8::MAX, "deep interior saturates cleanly to 255");
}

/// A copy of Noto Serif whose `'A'` (`gid = 4`) outline is replaced with a
/// counter-clockwise rectangle so emboldening sees positive signed area.
fn noto_serif_with_ccw_a() -> Vec<u8> {
    let mut data = include_bytes!("../fixtures/font-face/NotoSerif-Regular.ttf").to_vec();
    let table_offset = |tag: &[u8; 4]| {
        let tables = u16::from_be_bytes([data[4], data[5]]) as usize;
        (0..tables)
            .map(|index| 12 + index * 16)
            .find(|record| &data[*record..*record + 4] == tag)
            .map(|record| u32::from_be_bytes(data[record + 8..record + 12].try_into().unwrap()) as usize)
            .expect("table present in Noto Serif")
    };
    let loca = table_offset(b"loca");
    let glyf = table_offset(b"glyf");
    let gid = 4usize;
    let start = usize::from(u16::from_be_bytes([data[loca + gid * 2], data[loca + gid * 2 + 1]])) * 2;
    let end = usize::from(u16::from_be_bytes([
        data[loca + (gid + 1) * 2],
        data[loca + (gid + 1) * 2 + 1],
    ])) * 2;
    data[glyf + start..glyf + end].fill(0);

    let mut glyph = Vec::with_capacity(34);
    for value in [1i16, 200, 0, 600, 1400, 3, 0] {
        glyph.extend_from_slice(&value.to_be_bytes());
    }
    glyph.extend_from_slice(&[0x01, 0x01, 0x01, 0x01]);
    for delta in [200i16, 400, 0, -400, 0, 0, 1400, 0] {
        glyph.extend_from_slice(&delta.to_be_bytes());
    }
    data[glyf + start..glyf + start + glyph.len()].copy_from_slice(&glyph);
    data
}

#[test]
fn bold_expands_counter_clockwise_outlines_too() {
    let mut font_system = FontSystem::new();
    assert!(font_system.register_font_face("CcwA", 400, crate::FontStyle::Normal, noto_serif_with_ccw_a()));
    let mut atlas = GlyphAtlas::new();
    let (regular_ink, regular_width, _) = measure_ink(&mut font_system, &mut atlas, "A", Some("CcwA"), 48.0, 400);
    let (bold_ink, bold_width, _) = measure_ink(&mut font_system, &mut atlas, "A", Some("CcwA"), 48.0, 700);
    assert!(
        bold_ink > regular_ink,
        "counter-clockwise outline must expand under bold: {bold_ink} against {regular_ink}"
    );
    assert!(
        bold_width >= regular_width,
        "counter-clockwise outline must not narrow: {bold_width} against {regular_width}"
    );
}

#[cfg(feature = "embedded-font")]
#[test]
fn pixel_raster_mode_thresholds_to_binary_coverage_and_leaves_smooth_region_identical() {
    let mut reference_fonts = FontSystem::new();
    let mut reference_atlas = GlyphAtlas::new();
    let reference_shaped = shape(&mut reference_fonts, "O", 20.0, 24.0);
    let ref_glyph = &reference_shaped.lines[0].glyphs[0];
    let (ref_smooth_key, ref_smooth_cache) = ref_glyph.raster_keys(1.0);
    let ref_smooth_region = reference_atlas
        .get_or_insert(&mut reference_fonts, ref_smooth_key, ref_smooth_cache)
        .expect("rasterize reference smooth glyph");
    let ref_smooth_bytes = read_region(&reference_atlas, ref_smooth_region);
    assert!(
        ref_smooth_bytes.iter().any(|&v| v > 0 && v < u8::MAX),
        "smooth curved glyph must carry antialiased fractional edge coverage"
    );

    let mut shared_fonts = FontSystem::new();
    let mut shared_atlas = GlyphAtlas::new();
    let shaped = shape(&mut shared_fonts, "O", 20.0, 24.0);
    let glyph = &shaped.lines[0].glyphs[0];

    let (pixel_key, pixel_cache) = glyph.raster_keys_with_mode(1.0, crate::GlyphRasterMode::Pixel);
    let (smooth_key, smooth_cache) = glyph.raster_keys_with_mode(1.0, crate::GlyphRasterMode::Smooth);
    let (sdf_key, sdf_cache) = glyph.raster_keys_with_mode(1.0, crate::GlyphRasterMode::Sdf);
    assert_ne!(pixel_key, smooth_key);
    assert_ne!(pixel_key, sdf_key);
    assert!(pixel_key.flags.contains(cosmic_text::CacheKeyFlags::DISABLE_HINTING));

    let pixel_region = shared_atlas
        .get_or_insert(&mut shared_fonts, pixel_key, pixel_cache)
        .expect("rasterize pixel glyph");
    let smooth_region = shared_atlas
        .get_or_insert(&mut shared_fonts, smooth_key, smooth_cache)
        .expect("rasterize smooth glyph alongside pixel glyph");
    let _sdf_region = shared_atlas
        .get_or_insert(&mut shared_fonts, sdf_key, sdf_cache)
        .expect("rasterize sdf glyph alongside pixel and smooth glyphs");
    assert_eq!(shared_atlas.glyph_count(), 3);

    let pixel_bytes = read_region(&shared_atlas, pixel_region);
    assert!(
        pixel_bytes.contains(&u8::MAX) && pixel_bytes.iter().all(|&v| v == 0 || v == u8::MAX),
        "Pixel raster mode must produce strictly binary 0/255 coverage"
    );
    assert_eq!(
        read_region(&shared_atlas, smooth_region),
        ref_smooth_bytes,
        "coexisting Pixel and Sdf glyphs in one GlyphAtlas must leave Smooth glyph mask bytes identical"
    );
}
