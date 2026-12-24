//! TrueType SFNT compiler for pixel-grid AngelCode BMFont assets.
//!
//! Converts each BMFont glyph's 1-bit pixel mask into exact pixel-aligned
//! clockwise horizontal scanline rectangles in `glyf`/`loca`, with full
//! Unicode `cmap` (format 12), `hmtx`, `hhea`, `OS/2` (`USE_TYPO_METRICS`),
//! `name`, `post`, and multi-subtable `kern` (format 0) tables so the engine's
//! `FontLoader`, `FontSystem`, `TextShaper`, and `GlyphAtlas` render `.fnt`
//! assets natively without a parallel bitmap shaper.

use std::collections::BTreeMap;

use image::RgbaImage;

use super::{BmfontChar, BmfontData};

const MAX_BMFONT_TOTAL_CONTOURS: usize = 524_288;
const MAX_KERN_FORMAT0_PAIRS_PER_SUBTABLE: usize = 10_920;

#[derive(Clone, Copy)]
struct PixelRect {
    x0: i16,
    y0: i16,
    x1: i16,
    y1: i16,
}

struct CompiledGlyph {
    label: Option<u32>,
    advance_width: u16,
    lsb: i16,
    glyf_bytes: Vec<u8>,
}

struct HheaMetrics {
    ascender: i16,
    descender: i16,
    advance_max: u16,
    min_lsb: i16,
    min_rsb: i16,
    x_max_extent: i16,
    num_glyphs: u16,
}

#[derive(Clone, Copy)]
struct GlyphCompileEnv {
    base: i64,
    scale: i64,
    alpha_threshold: u8,
}

pub(crate) fn compile_bmfont_sfnt<F>(
    bmfont: &BmfontData,
    alpha_threshold: u8,
    mut load_page: F,
) -> Result<Vec<u8>, String>
where
    F: FnMut(u16) -> Result<RgbaImage, String>,
{
    if bmfont.chars.len() >= 65_535 {
        return Err(format!(
            "BMFont glyph count {} exceeds TrueType 65535 glyph limit",
            bmfont.chars.len()
        ));
    }
    let em_px = u32::from(bmfont.size_px.max(1));
    let scale_u32 = (16_384 / em_px).clamp(1, 64);
    let units_per_em_u64 = u64::from(em_px) * u64::from(scale_u32);
    let units_per_em = u16::try_from(units_per_em_u64)
        .ok()
        .filter(|&upem| (16..=16_384).contains(&upem))
        .ok_or_else(|| format!("BMFont units_per_em {units_per_em_u64} lies outside TrueType 16..=16384"))?;
    let scale = i64::from(scale_u32);
    let base = i64::from(bmfont.base);
    let line_height = i64::from(bmfont.line_height.max(1));

    let ascender = checked_font_i16(base * scale, "ascender")?;
    let descent_px = if line_height >= base { line_height - base } else { 0 };
    let descender = checked_font_i16(-(descent_px * scale), "descender")?;
    let env = GlyphCompileEnv {
        base,
        scale,
        alpha_threshold,
    };

    let mut chars_by_page: BTreeMap<u16, Vec<usize>> = BTreeMap::new();
    let mut codepoint_to_gid = BTreeMap::new();
    for (idx, ch) in bmfont.chars.iter().enumerate() {
        let gid = (idx + 1) as u16;
        codepoint_to_gid.insert(ch.id, gid);
        chars_by_page.entry(ch.page).or_default().push(idx);
    }

    let mut compiled_chars: Vec<Option<CompiledGlyph>> = (0..bmfont.chars.len()).map(|_| None).collect();
    let mut remaining_contours = MAX_BMFONT_TOTAL_CONTOURS;

    for &page_id in bmfont.pages.keys() {
        let page_img = load_page(page_id)?;
        if let Some(indices) = chars_by_page.get(&page_id) {
            for &char_idx in indices {
                let ch = &bmfont.chars[char_idx];
                compiled_chars[char_idx] = Some(compile_char_glyph(ch, &page_img, env, &mut remaining_contours)?);
            }
        }
    }

    let mut glyphs = Vec::with_capacity(1 + bmfont.chars.len());
    glyphs.push(build_notdef_glyph(i64::from(em_px), base, scale)?);
    for (idx, slot) in compiled_chars.into_iter().enumerate() {
        let g = slot.ok_or_else(|| format!("BMFont glyph index {idx} remained uncompiled"))?;
        glyphs.push(g);
    }

    let mut max_points = 0u16;
    let mut max_contours = 0u16;
    let mut global_bbox: Option<[i16; 4]> = None;
    let mut advance_max = 0u16;
    let mut min_lsb = i16::MAX;
    let mut min_rsb = i16::MAX;
    let mut x_max_extent = i16::MIN;

    for g in &glyphs {
        advance_max = advance_max.max(g.advance_width);
        if !g.glyf_bytes.is_empty() {
            let contours = i16::from_be_bytes([g.glyf_bytes[0], g.glyf_bytes[1]]).max(0) as u16;
            let points = contours
                .checked_mul(4)
                .ok_or_else(|| format!("BMFont glyph {} point count overflows u16", glyph_name(g.label)))?;
            max_contours = max_contours.max(contours);
            max_points = max_points.max(points);
            let x_min = i16::from_be_bytes([g.glyf_bytes[2], g.glyf_bytes[3]]);
            let y_min = i16::from_be_bytes([g.glyf_bytes[4], g.glyf_bytes[5]]);
            let x_max = i16::from_be_bytes([g.glyf_bytes[6], g.glyf_bytes[7]]);
            let y_max = i16::from_be_bytes([g.glyf_bytes[8], g.glyf_bytes[9]]);
            global_bbox = Some(match global_bbox {
                None => [x_min, y_min, x_max, y_max],
                Some([bx0, by0, bx1, by1]) => [bx0.min(x_min), by0.min(y_min), bx1.max(x_max), by1.max(y_max)],
            });
            min_lsb = min_lsb.min(g.lsb);
            let rsb_raw = i64::from(g.advance_width) - i64::from(g.lsb) - (i64::from(x_max) - i64::from(x_min));
            let rsb = i16::try_from(rsb_raw).map_err(|_| {
                format!(
                    "BMFont glyph {} right side bearing {rsb_raw} overflows i16 font units",
                    glyph_name(g.label)
                )
            })?;
            min_rsb = min_rsb.min(rsb);
            let extent_raw = i64::from(g.lsb) + (i64::from(x_max) - i64::from(x_min));
            let extent = i16::try_from(extent_raw).map_err(|_| {
                format!(
                    "BMFont glyph {} xMaxExtent {extent_raw} overflows i16 font units",
                    glyph_name(g.label)
                )
            })?;
            x_max_extent = x_max_extent.max(extent);
        }
    }
    let default_xmax = checked_font_i16(i64::from(units_per_em), "default bbox xMax")?;
    let [bbox_x0, bbox_y0, bbox_x1, bbox_y1] = global_bbox.unwrap_or([0, descender, default_xmax, ascender]);
    if min_lsb == i16::MAX {
        min_lsb = 0;
        min_rsb = 0;
        x_max_extent = 0;
    }

    let (glyf_table, loca_table) = build_glyf_and_loca(&glyphs)?;
    let hmtx_table = build_hmtx(&glyphs);
    let num_glyphs = glyphs.len() as u16;
    let hhea_table = build_hhea(HheaMetrics {
        ascender,
        descender,
        advance_max,
        min_lsb,
        min_rsb,
        x_max_extent,
        num_glyphs,
    });
    let maxp_table = build_maxp(num_glyphs, max_points, max_contours);
    let os2_table = build_os2(bmfont, units_per_em, ascender, descender, &codepoint_to_gid)?;
    let name_table = build_name(&bmfont.face, bmfont.bold, bmfont.italic)?;
    let post_table = build_post();
    let cmap_table = build_cmap(&codepoint_to_gid);
    let head_table = build_head(
        units_per_em,
        [bbox_x0, bbox_y0, bbox_x1, bbox_y1],
        bmfont.bold,
        bmfont.italic,
    );

    let mut tables: BTreeMap<[u8; 4], Vec<u8>> = BTreeMap::new();
    tables.insert(*b"OS/2", os2_table);
    tables.insert(*b"cmap", cmap_table);
    tables.insert(*b"glyf", glyf_table);
    tables.insert(*b"head", head_table);
    tables.insert(*b"hhea", hhea_table);
    tables.insert(*b"hmtx", hmtx_table);
    tables.insert(*b"loca", loca_table);
    tables.insert(*b"maxp", maxp_table);
    tables.insert(*b"name", name_table);
    tables.insert(*b"post", post_table);

    if let Some(kern_table) = build_kern(bmfont, &codepoint_to_gid, scale)? {
        tables.insert(*b"kern", kern_table);
    }

    Ok(assemble_sfnt(tables))
}

fn compile_char_glyph(
    ch: &BmfontChar,
    page: &RgbaImage,
    env: GlyphCompileEnv,
    remaining_contours: &mut usize,
) -> Result<CompiledGlyph, String> {
    let (pw, ph) = page.dimensions();
    let x_end = u64::from(ch.x) + u64::from(ch.width);
    let y_end = u64::from(ch.y) + u64::from(ch.height);
    if x_end > u64::from(pw) || y_end > u64::from(ph) {
        return Err(format!(
            "BMFont glyph {} rect ({}, {}, {}, {}) exceeds page {} bounds {}x{}",
            ch.id, ch.x, ch.y, ch.width, ch.height, ch.page, pw, ph
        ));
    }
    if ch.xadvance < 0 {
        return Err(format!("BMFont glyph {} has negative xadvance {}", ch.id, ch.xadvance));
    }
    let advance_raw = i64::from(ch.xadvance) * env.scale;
    let advance_width = u16::try_from(advance_raw).map_err(|_| {
        format!(
            "BMFont glyph {} scaled advanceWidth {advance_raw} overflows u16 font units",
            ch.id
        )
    })?;

    let mut rects: Vec<PixelRect> = Vec::new();
    for py in 0..u32::from(ch.height) {
        let y_row = i64::from(ch.yoffset) + i64::from(py);
        let y_top = checked_glyph_i16(ch.id, "y_top", (env.base - y_row) * env.scale)?;
        let y_bot = checked_glyph_i16(ch.id, "y_bottom", (env.base - (y_row + 1)) * env.scale)?;
        if y_top <= y_bot {
            continue;
        }
        let mut run_start: Option<u32> = None;
        for px in 0..u32::from(ch.width) {
            let rgba = page.get_pixel(u32::from(ch.x) + px, u32::from(ch.y) + py).0;
            let cov = sample_channel(rgba, ch.chnl);
            if cov >= env.alpha_threshold {
                if run_start.is_none() {
                    run_start = Some(px);
                }
            } else if let Some(start) = run_start.take() {
                push_merged_rect(&mut rects, ch, [start, px], [y_bot, y_top], env.scale)?;
            }
        }
        if let Some(start) = run_start {
            push_merged_rect(&mut rects, ch, [start, u32::from(ch.width)], [y_bot, y_top], env.scale)?;
        }
    }

    if rects.len() > *remaining_contours {
        return Err(format!(
            "BMFont total contour count exceeds maximum {MAX_BMFONT_TOTAL_CONTOURS}"
        ));
    }
    *remaining_contours -= rects.len();

    if rects.is_empty() {
        return Ok(CompiledGlyph {
            label: Some(ch.id),
            advance_width,
            lsb: 0,
            glyf_bytes: Vec::new(),
        });
    }
    let glyf_bytes = encode_rect_contours(Some(ch.id), &rects)?;
    let lsb = i16::from_be_bytes([glyf_bytes[2], glyf_bytes[3]]);
    Ok(CompiledGlyph {
        label: Some(ch.id),
        advance_width,
        lsb,
        glyf_bytes,
    })
}

fn push_merged_rect(
    rects: &mut Vec<PixelRect>,
    ch: &BmfontChar,
    x_span: [u32; 2],
    y_span: [i16; 2],
    scale: i64,
) -> Result<(), String> {
    let x0 = checked_glyph_i16(ch.id, "x0", (i64::from(ch.xoffset) + i64::from(x_span[0])) * scale)?;
    let x1 = checked_glyph_i16(ch.id, "x1", (i64::from(ch.xoffset) + i64::from(x_span[1])) * scale)?;
    let [y0, y1] = y_span;
    if x1 <= x0 {
        return Ok(());
    }
    if let Some(prev) = rects
        .iter_mut()
        .rev()
        .take(8)
        .find(|r| r.x0 == x0 && r.x1 == x1 && r.y0 == y1)
    {
        prev.y0 = y0;
        return Ok(());
    }
    rects.push(PixelRect { x0, y0, x1, y1 });
    Ok(())
}

fn sample_channel(rgba: [u8; 4], chnl: u8) -> u8 {
    match chnl {
        1 => rgba[2],
        2 => rgba[1],
        4 => rgba[0],
        8 => rgba[3],
        _ => {
            if rgba[3] < 255 {
                rgba[3]
            } else {
                rgba[0].max(rgba[1]).max(rgba[2])
            }
        }
    }
}

fn build_notdef_glyph(em_px: i64, base: i64, scale: i64) -> Result<CompiledGlyph, String> {
    let w = (em_px / 2).max(2);
    let h = base.max(2);
    let x1 = checked_font_i16((w - 1).max(1) * scale, ".notdef x1")?;
    let y1 = checked_font_i16(h * scale, ".notdef y1")?;
    let rect = PixelRect { x0: 0, y0: 0, x1, y1 };
    let glyf_bytes = encode_rect_contours(None, &[rect])?;
    let advance_raw = (w * scale).max(1);
    let advance_width = u16::try_from(advance_raw)
        .map_err(|_| format!("BMFont .notdef advanceWidth {advance_raw} overflows u16 font units"))?;
    Ok(CompiledGlyph {
        label: None,
        advance_width,
        lsb: 0,
        glyf_bytes,
    })
}

fn encode_rect_contours(glyph_id: Option<u32>, rects: &[PixelRect]) -> Result<Vec<u8>, String> {
    if rects.len() > i16::MAX as usize / 4 {
        return Err(format!(
            "BMFont glyph {} contour count {} exceeds TrueType simple glyph limit",
            glyph_name(glyph_id),
            rects.len()
        ));
    }
    let mut x_min = i16::MAX;
    let mut y_min = i16::MAX;
    let mut x_max = i16::MIN;
    let mut y_max = i16::MIN;
    for r in rects {
        x_min = x_min.min(r.x0);
        y_min = y_min.min(r.y0);
        x_max = x_max.max(r.x1);
        y_max = y_max.max(r.y1);
    }

    let mut buf = Vec::with_capacity(12 + rects.len() * 20);
    buf.extend_from_slice(&(rects.len() as i16).to_be_bytes());
    buf.extend_from_slice(&x_min.to_be_bytes());
    buf.extend_from_slice(&y_min.to_be_bytes());
    buf.extend_from_slice(&x_max.to_be_bytes());
    buf.extend_from_slice(&y_max.to_be_bytes());

    for idx in 0..rects.len() {
        let end_pt = (idx * 4 + 3) as u16;
        buf.extend_from_slice(&end_pt.to_be_bytes());
    }
    buf.extend_from_slice(&0u16.to_be_bytes());

    let point_count = rects.len() * 4;
    buf.resize(buf.len() + point_count, 0x01);

    let mut prev_x = 0i64;
    for r in rects {
        for &px in &[r.x0, r.x0, r.x1, r.x1] {
            let raw_dx = i64::from(px) - prev_x;
            let dx = i16::try_from(raw_dx).map_err(|_| {
                format!(
                    "BMFont glyph {} contour delta x {raw_dx} overflows i16 font units",
                    glyph_name(glyph_id)
                )
            })?;
            buf.extend_from_slice(&dx.to_be_bytes());
            prev_x += i64::from(dx);
        }
    }
    let mut prev_y = 0i64;
    for r in rects {
        for &py in &[r.y0, r.y1, r.y1, r.y0] {
            let raw_dy = i64::from(py) - prev_y;
            let dy = i16::try_from(raw_dy).map_err(|_| {
                format!(
                    "BMFont glyph {} contour delta y {raw_dy} overflows i16 font units",
                    glyph_name(glyph_id)
                )
            })?;
            buf.extend_from_slice(&dy.to_be_bytes());
            prev_y += i64::from(dy);
        }
    }

    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
    Ok(buf)
}

fn build_glyf_and_loca(glyphs: &[CompiledGlyph]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let total_glyf: usize = glyphs
        .iter()
        .try_fold(0usize, |acc, g| acc.checked_add((g.glyf_bytes.len() + 3) & !3))
        .ok_or_else(|| "BMFont glyf table byte length overflows".to_string())?;
    let _ = u32::try_from(total_glyf).map_err(|_| "BMFont glyf table exceeds 4 GiB TrueType loca limit".to_string())?;

    let mut glyf = Vec::with_capacity(total_glyf.max(4));
    let mut loca = Vec::with_capacity((glyphs.len() + 1) * 4);
    for g in glyphs {
        loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
        glyf.extend_from_slice(&g.glyf_bytes);
        while !glyf.len().is_multiple_of(4) {
            glyf.push(0);
        }
    }
    loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
    if glyf.is_empty() {
        glyf.extend_from_slice(&[0; 4]);
    }
    Ok((glyf, loca))
}

fn build_hmtx(glyphs: &[CompiledGlyph]) -> Vec<u8> {
    let mut hmtx = Vec::with_capacity(glyphs.len() * 4);
    for g in glyphs {
        hmtx.extend_from_slice(&g.advance_width.to_be_bytes());
        hmtx.extend_from_slice(&g.lsb.to_be_bytes());
    }
    hmtx
}

fn build_hhea(metrics: HheaMetrics) -> Vec<u8> {
    let mut b = Vec::with_capacity(36);
    b.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    b.extend_from_slice(&metrics.ascender.to_be_bytes());
    b.extend_from_slice(&metrics.descender.to_be_bytes());
    b.extend_from_slice(&0i16.to_be_bytes());
    b.extend_from_slice(&metrics.advance_max.to_be_bytes());
    b.extend_from_slice(&metrics.min_lsb.to_be_bytes());
    b.extend_from_slice(&metrics.min_rsb.to_be_bytes());
    b.extend_from_slice(&metrics.x_max_extent.to_be_bytes());
    b.extend_from_slice(&1i16.to_be_bytes());
    b.extend_from_slice(&0i16.to_be_bytes());
    b.extend_from_slice(&0i16.to_be_bytes());
    b.extend_from_slice(&[0u8; 8]);
    b.extend_from_slice(&0i16.to_be_bytes());
    b.extend_from_slice(&metrics.num_glyphs.to_be_bytes());
    b
}

fn build_maxp(num_glyphs: u16, max_points: u16, max_contours: u16) -> Vec<u8> {
    let mut b = Vec::with_capacity(32);
    b.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    b.extend_from_slice(&num_glyphs.to_be_bytes());
    b.extend_from_slice(&max_points.to_be_bytes());
    b.extend_from_slice(&max_contours.to_be_bytes());
    b.extend_from_slice(&[0u8; 22]);
    b
}

fn build_os2(
    bmfont: &BmfontData,
    units_per_em: u16,
    ascender: i16,
    descender: i16,
    cmap: &BTreeMap<u32, u16>,
) -> Result<Vec<u8>, String> {
    let first_char = cmap.keys().next().copied().unwrap_or(0x20).min(0xFFFF) as u16;
    let last_char = cmap.keys().next_back().copied().unwrap_or(0x20).min(0xFFFF) as u16;
    let weight: u16 = if bmfont.bold { 700 } else { 400 };
    let mut fs_selection: u16 = 0x0080;
    if bmfont.italic {
        fs_selection |= 0x0001;
    }
    if bmfont.bold {
        fs_selection |= 0x0020;
    }
    if !bmfont.italic && !bmfont.bold {
        fs_selection |= 0x0040;
    }
    let half_em = checked_font_i16(i64::from(units_per_em) / 2, "OS/2 half_em")?;
    let strike_size = checked_font_i16((i64::from(units_per_em) / 16).max(1), "OS/2 yStrikeoutSize")?;

    let mut b = Vec::with_capacity(96);
    b.extend_from_slice(&4u16.to_be_bytes());
    b.extend_from_slice(&half_em.to_be_bytes());
    b.extend_from_slice(&weight.to_be_bytes());
    b.extend_from_slice(&5u16.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes());
    b.extend_from_slice(&half_em.to_be_bytes());
    b.extend_from_slice(&half_em.to_be_bytes());
    b.extend_from_slice(&0i16.to_be_bytes());
    b.extend_from_slice(&0i16.to_be_bytes());
    b.extend_from_slice(&half_em.to_be_bytes());
    b.extend_from_slice(&half_em.to_be_bytes());
    b.extend_from_slice(&0i16.to_be_bytes());
    b.extend_from_slice(&half_em.to_be_bytes());
    b.extend_from_slice(&strike_size.to_be_bytes());
    b.extend_from_slice(&(ascender / 3).to_be_bytes());
    b.extend_from_slice(&0i16.to_be_bytes());
    b.extend_from_slice(&[0u8; 10]);
    b.extend_from_slice(&[0u8; 16]);
    b.extend_from_slice(b"ACAC");
    b.extend_from_slice(&fs_selection.to_be_bytes());
    b.extend_from_slice(&first_char.to_be_bytes());
    b.extend_from_slice(&last_char.to_be_bytes());
    b.extend_from_slice(&ascender.to_be_bytes());
    b.extend_from_slice(&descender.to_be_bytes());
    b.extend_from_slice(&0i16.to_be_bytes());
    b.extend_from_slice(&(ascender.max(0) as u16).to_be_bytes());
    b.extend_from_slice(&(descender.unsigned_abs()).to_be_bytes());
    b.extend_from_slice(&1u32.to_be_bytes());
    b.extend_from_slice(&0u32.to_be_bytes());
    b.extend_from_slice(&(ascender / 2).to_be_bytes());
    b.extend_from_slice(&ascender.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes());
    b.extend_from_slice(&0x0020u16.to_be_bytes());
    b.extend_from_slice(&2u16.to_be_bytes());
    Ok(b)
}

fn build_name(family: &str, bold: bool, italic: bool) -> Result<Vec<u8>, String> {
    let subfamily = match (bold, italic) {
        (false, false) => "Regular",
        (true, false) => "Bold",
        (false, true) => "Italic",
        (true, true) => "Bold Italic",
    };
    let full_name = format!("{family} {subfamily}");
    let ps_name: String = full_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let ps_name = if ps_name.is_empty() {
        "BMFont-Regular".to_string()
    } else {
        ps_name
    };
    let entries: [(u16, &str); 5] = [
        (1, family),
        (2, subfamily),
        (3, &full_name),
        (4, &full_name),
        (6, &ps_name),
    ];

    let mut string_storage = Vec::new();
    let mut records = Vec::with_capacity(entries.len() * 12);
    for (name_id, value) in entries {
        let offset = u16::try_from(string_storage.len())
            .map_err(|_| "BMFont SFNT name string table overflows u16".to_string())?;
        for code_unit in value.encode_utf16() {
            string_storage.extend_from_slice(&code_unit.to_be_bytes());
        }
        let end = u16::try_from(string_storage.len())
            .map_err(|_| "BMFont SFNT name string table overflows u16".to_string())?;
        let length = end - offset;
        records.extend_from_slice(&3u16.to_be_bytes());
        records.extend_from_slice(&1u16.to_be_bytes());
        records.extend_from_slice(&0x0409u16.to_be_bytes());
        records.extend_from_slice(&name_id.to_be_bytes());
        records.extend_from_slice(&length.to_be_bytes());
        records.extend_from_slice(&offset.to_be_bytes());
    }

    let storage_offset = (6 + records.len()) as u16;
    let mut b = Vec::with_capacity(usize::from(storage_offset) + string_storage.len());
    b.extend_from_slice(&0u16.to_be_bytes());
    b.extend_from_slice(&(entries.len() as u16).to_be_bytes());
    b.extend_from_slice(&storage_offset.to_be_bytes());
    b.extend_from_slice(&records);
    b.extend_from_slice(&string_storage);
    Ok(b)
}

fn build_post() -> Vec<u8> {
    let mut b = Vec::with_capacity(32);
    b.extend_from_slice(&0x0003_0000u32.to_be_bytes());
    b.extend_from_slice(&0i32.to_be_bytes());
    b.extend_from_slice(&(-64i16).to_be_bytes());
    b.extend_from_slice(&64i16.to_be_bytes());
    b.extend_from_slice(&0u32.to_be_bytes());
    b.extend_from_slice(&[0u8; 16]);
    b
}

fn build_cmap(codepoint_to_gid: &BTreeMap<u32, u16>) -> Vec<u8> {
    let mut groups: Vec<(u32, u32, u32)> = Vec::new();
    for (&cp, &gid) in codepoint_to_gid {
        let gid32 = u32::from(gid);
        if let Some(last) = groups.last_mut()
            && cp == last.1.saturating_add(1)
            && gid32 == last.2.saturating_add(cp - last.0)
        {
            last.1 = cp;
            continue;
        }
        groups.push((cp, cp, gid32));
    }

    let subtable_len = (16 + groups.len() * 12) as u32;
    let mut sub12 = Vec::with_capacity(subtable_len as usize);
    sub12.extend_from_slice(&12u16.to_be_bytes());
    sub12.extend_from_slice(&0u16.to_be_bytes());
    sub12.extend_from_slice(&subtable_len.to_be_bytes());
    sub12.extend_from_slice(&0u32.to_be_bytes());
    sub12.extend_from_slice(&(groups.len() as u32).to_be_bytes());
    for (start_cp, end_cp, start_gid) in groups {
        sub12.extend_from_slice(&start_cp.to_be_bytes());
        sub12.extend_from_slice(&end_cp.to_be_bytes());
        sub12.extend_from_slice(&start_gid.to_be_bytes());
    }

    let offset = 4u32 + 2 * 8;
    let mut cmap = Vec::with_capacity(offset as usize + sub12.len());
    cmap.extend_from_slice(&0u16.to_be_bytes());
    cmap.extend_from_slice(&2u16.to_be_bytes());
    cmap.extend_from_slice(&0u16.to_be_bytes());
    cmap.extend_from_slice(&4u16.to_be_bytes());
    cmap.extend_from_slice(&offset.to_be_bytes());
    cmap.extend_from_slice(&3u16.to_be_bytes());
    cmap.extend_from_slice(&10u16.to_be_bytes());
    cmap.extend_from_slice(&offset.to_be_bytes());
    cmap.extend_from_slice(&sub12);
    cmap
}

#[derive(Clone, Copy)]
struct KernPair {
    left: u16,
    right: u16,
    val: i16,
    first: u32,
    second: u32,
}

fn build_kern(
    bmfont: &BmfontData,
    codepoint_to_gid: &BTreeMap<u32, u16>,
    scale: i64,
) -> Result<Option<Vec<u8>>, String> {
    let mut pairs: Vec<KernPair> = Vec::new();
    for k in &bmfont.kernings {
        let (Some(&left), Some(&right)) = (codepoint_to_gid.get(&k.first), codepoint_to_gid.get(&k.second)) else {
            continue;
        };
        let raw_val = i64::from(k.amount) * scale;
        let val = i16::try_from(raw_val).map_err(|_| {
            format!(
                "BMFont kerning ({}, {}) scaled value {raw_val} overflows i16 font units",
                k.first, k.second
            )
        })?;
        pairs.push(KernPair {
            left,
            right,
            val,
            first: k.first,
            second: k.second,
        });
    }
    pairs.sort_by_key(|p| (p.left, p.right));
    for win in pairs.windows(2) {
        if (win[0].left, win[0].right) == (win[1].left, win[1].right) && win[0].val != win[1].val {
            return Err(format!(
                "BMFont defines conflicting kerning amounts ({} vs {}) for pair ({}, {})",
                win[0].val, win[1].val, win[0].first, win[0].second
            ));
        }
    }
    pairs.dedup_by_key(|p| (p.left, p.right));
    pairs.retain(|p| p.val != 0);
    if pairs.is_empty() {
        return Ok(None);
    }

    let subtables: Vec<&[KernPair]> = pairs.chunks(MAX_KERN_FORMAT0_PAIRS_PER_SUBTABLE).collect();
    let n_tables = u16::try_from(subtables.len())
        .map_err(|_| format!("BMFont kern subtable count {} overflows u16", subtables.len()))?;
    let total_bytes: usize = 4 + subtables.iter().map(|chunk| 14 + chunk.len() * 6).sum::<usize>();

    let mut b = Vec::with_capacity(total_bytes);
    b.extend_from_slice(&0u16.to_be_bytes());
    b.extend_from_slice(&n_tables.to_be_bytes());
    for chunk in subtables {
        let n_pairs = chunk.len() as u16;
        let entry_selector = (15 - n_pairs.leading_zeros()) as u16;
        let search_range = (1u16 << entry_selector) * 6;
        let range_shift = n_pairs * 6 - search_range;
        let sub_len = 14u16 + n_pairs * 6;

        b.extend_from_slice(&0u16.to_be_bytes());
        b.extend_from_slice(&sub_len.to_be_bytes());
        b.extend_from_slice(&0x0001u16.to_be_bytes());
        b.extend_from_slice(&n_pairs.to_be_bytes());
        b.extend_from_slice(&search_range.to_be_bytes());
        b.extend_from_slice(&entry_selector.to_be_bytes());
        b.extend_from_slice(&range_shift.to_be_bytes());
        for pair in chunk {
            b.extend_from_slice(&pair.left.to_be_bytes());
            b.extend_from_slice(&pair.right.to_be_bytes());
            b.extend_from_slice(&pair.val.to_be_bytes());
        }
    }
    Ok(Some(b))
}

fn build_head(units_per_em: u16, bbox: [i16; 4], bold: bool, italic: bool) -> Vec<u8> {
    let mut mac_style = 0u16;
    if bold {
        mac_style |= 1;
    }
    if italic {
        mac_style |= 2;
    }
    let mut b = Vec::with_capacity(54);
    b.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    b.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    b.extend_from_slice(&0u32.to_be_bytes());
    b.extend_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
    b.extend_from_slice(&0x000Bu16.to_be_bytes());
    b.extend_from_slice(&units_per_em.to_be_bytes());
    b.extend_from_slice(&0i64.to_be_bytes());
    b.extend_from_slice(&0i64.to_be_bytes());
    b.extend_from_slice(&bbox[0].to_be_bytes());
    b.extend_from_slice(&bbox[1].to_be_bytes());
    b.extend_from_slice(&bbox[2].to_be_bytes());
    b.extend_from_slice(&bbox[3].to_be_bytes());
    b.extend_from_slice(&mac_style.to_be_bytes());
    b.extend_from_slice(&8u16.to_be_bytes());
    b.extend_from_slice(&2i16.to_be_bytes());
    b.extend_from_slice(&1i16.to_be_bytes());
    b.extend_from_slice(&0i16.to_be_bytes());
    b
}

fn assemble_sfnt(tables: BTreeMap<[u8; 4], Vec<u8>>) -> Vec<u8> {
    let num_tables = tables.len() as u16;
    let entry_selector = (15 - num_tables.leading_zeros()) as u16;
    let search_range = (1u16 << entry_selector) * 16;
    let range_shift = num_tables * 16 - search_range;

    let dir_size = 12 + usize::from(num_tables) * 16;
    let total_body: usize = tables.values().map(|v| (v.len() + 3) & !3).sum();
    let mut out = Vec::with_capacity(dir_size + total_body);

    out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    out.extend_from_slice(&num_tables.to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&entry_selector.to_be_bytes());
    out.extend_from_slice(&range_shift.to_be_bytes());

    let mut running_offset = dir_size as u32;
    let mut head_offset = None;
    for (tag, data) in &tables {
        if tag == b"head" {
            head_offset = Some(running_offset as usize);
        }
        let checksum = sfnt_checksum(data);
        let length = data.len() as u32;
        out.extend_from_slice(tag);
        out.extend_from_slice(&checksum.to_be_bytes());
        out.extend_from_slice(&running_offset.to_be_bytes());
        out.extend_from_slice(&length.to_be_bytes());
        running_offset += (length + 3) & !3;
    }

    for data in tables.values() {
        out.extend_from_slice(data);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
    }

    if let Some(hoff) = head_offset {
        let total_sum = sfnt_checksum(&out);
        let adjustment = 0xB1B0_AFBAu32.wrapping_sub(total_sum);
        out[hoff + 8..hoff + 12].copy_from_slice(&adjustment.to_be_bytes());
    }
    out
}

fn sfnt_checksum(bytes: &[u8]) -> u32 {
    let mut sum = 0u32;
    let (chunks, rem) = bytes.as_chunks::<4>();
    for c in chunks {
        sum = sum.wrapping_add(u32::from_be_bytes(*c));
    }
    if !rem.is_empty() {
        let mut tail = [0u8; 4];
        tail[..rem.len()].copy_from_slice(rem);
        sum = sum.wrapping_add(u32::from_be_bytes(tail));
    }
    sum
}

fn checked_font_i16(val: i64, field: &str) -> Result<i16, String> {
    i16::try_from(val).map_err(|_| format!("BMFont {field} {val} overflows i16 font units"))
}

fn checked_glyph_i16(glyph_id: u32, field: &str, val: i64) -> Result<i16, String> {
    i16::try_from(val).map_err(|_| format!("BMFont glyph {glyph_id} {field} {val} overflows i16 font units"))
}

fn glyph_name(label: Option<u32>) -> String {
    match label {
        Some(cp) => cp.to_string(),
        None => ".notdef".to_string(),
    }
}
