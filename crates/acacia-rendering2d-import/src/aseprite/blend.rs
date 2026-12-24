//! Aseprite layer compositing and Porter-Duff / HSL blend modes.

use super::{
    AsepriteBlendMode, AsepriteCel, AsepriteCelContent, AsepriteColorDepth, AsepriteFile, AsepriteLayerType,
    AsepriteTileset, TILE_FLIP_DIAGONAL, TILE_FLIP_X, TILE_FLIP_Y,
};

/// Single reusable frame compositing buffer that lazily allocates its RGBA8
/// backing store and clears only the dirty bounding box between frames.
pub(crate) struct FrameCanvas {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    dirty: Option<([u32; 2], [u32; 2])>,
}

impl FrameCanvas {
    pub(crate) fn new(width: u16, height: u16) -> Self {
        Self {
            width: u32::from(width),
            height: u32::from(height),
            rgba: Vec::new(),
            dirty: None,
        }
    }

    pub(crate) fn width(&self) -> u32 {
        self.width
    }

    pub(crate) fn height(&self) -> u32 {
        self.height
    }

    pub(crate) fn rgba(&self) -> Option<&[u8]> {
        (!self.rgba.is_empty()).then_some(&self.rgba)
    }

    pub(crate) fn dirty_bounds(&self) -> Option<([u32; 2], [u32; 2])> {
        self.dirty
    }

    pub(crate) fn clear(&mut self) {
        let Some(([x0, y0], [x1, y1])) = self.dirty.take() else {
            return;
        };
        let stride = (self.width as usize) * 4;
        let col_start = (x0 as usize) * 4;
        let col_end = ((x1 as usize) + 1) * 4;
        for y in (y0 as usize)..=(y1 as usize) {
            let row = y * stride;
            self.rgba[row + col_start..row + col_end].fill(0);
        }
    }

    fn prepare_region(&mut self, min: [u32; 2], max: [u32; 2]) -> Result<&mut [u8], String> {
        if self.rgba.is_empty() {
            let byte_len = (self.width as usize)
                .checked_mul(self.height as usize)
                .and_then(|px| px.checked_mul(4))
                .ok_or_else(|| "canvas RGBA byte size overflows".to_string())?;
            self.rgba
                .try_reserve_exact(byte_len)
                .map_err(|err| format!("canvas RGBA allocation failed: {err}"))?;
            self.rgba.resize(byte_len, 0);
        }
        self.dirty = Some(match self.dirty {
            Some((prev_min, prev_max)) => (
                [prev_min[0].min(min[0]), prev_min[1].min(min[1])],
                [prev_max[0].max(max[0]), prev_max[1].max(max[1])],
            ),
            None => (min, max),
        });
        Ok(&mut self.rgba)
    }
}

#[derive(Clone, Copy)]
struct CelDrawStyle {
    origin: [i16; 2],
    is_background: bool,
    opacity: u8,
    blend_mode: AsepriteBlendMode,
}

#[derive(Clone, Copy)]
struct TilemapGrid<'a> {
    width_tiles: u16,
    height_tiles: u16,
    tile_id_mask: u32,
    x_flip_mask: u32,
    y_flip_mask: u32,
    diag_flip_mask: u32,
    tiles: &'a [u32],
}

/// Return a boolean mask of which layers in `file` are effectively visible,
/// propagating group layer visibility down through `child_level`.
pub(crate) fn resolve_visible_layers(file: &AsepriteFile, include_hidden: bool) -> Vec<bool> {
    if include_hidden {
        return vec![true; file.layers.len()];
    }
    let mut visible = Vec::with_capacity(file.layers.len());
    let mut group_stack: Vec<(u16, bool)> = Vec::new();
    for layer in &file.layers {
        while let Some(&(level, _)) = group_stack.last() {
            if level >= layer.child_level {
                group_stack.pop();
            } else {
                break;
            }
        }
        let parent_visible = group_stack.last().is_none_or(|&(_, vis)| vis);
        let self_visible = parent_visible && layer.visible;
        visible.push(self_visible);
        if layer.layer_type == AsepriteLayerType::Group {
            group_stack.push((layer.child_level, self_visible));
        }
    }
    visible
}

/// Composite frame `frame_index` into `canvas`, clearing any pixels touched by
/// the previous frame first.
pub(crate) fn composite_frame_into(
    file: &AsepriteFile,
    frame_index: usize,
    layer_visible: &[bool],
    canvas: &mut FrameCanvas,
) -> Result<(), String> {
    canvas.clear();
    let frame = file
        .frames
        .get(frame_index)
        .ok_or_else(|| format!("frame index {frame_index} out of bounds"))?;

    let mut ordered_cels: Vec<&AsepriteCel> = frame
        .cels
        .iter()
        .filter(|cel| {
            let idx = usize::from(cel.layer_index);
            idx < file.layers.len() && layer_visible.get(idx).copied().unwrap_or(false)
        })
        .collect();
    ordered_cels.sort_by_key(|cel| {
        let order = i64::from(cel.layer_index) + i64::from(cel.z_index);
        (order, cel.z_index, cel.layer_index)
    });

    for cel in ordered_cels {
        let layer_idx = usize::from(cel.layer_index);
        let layer = &file.layers[layer_idx];
        if layer.layer_type == AsepriteLayerType::Group {
            continue;
        }
        let resolved = resolve_cel_content(file, frame_index, cel)?;
        let opacity = mul_unorm8(layer.opacity, cel.opacity);
        if opacity == 0 {
            continue;
        }
        let style = CelDrawStyle {
            origin: [resolved.x, resolved.y],
            is_background: layer.is_background,
            opacity,
            blend_mode: layer.blend_mode,
        };
        match &resolved.content {
            AsepriteCelContent::Pixels { width, height, data } => {
                composite_pixel_cel(file, canvas, style, [*width, *height], data)?;
            }
            AsepriteCelContent::Tilemap {
                width_tiles,
                height_tiles,
                tile_id_mask,
                x_flip_mask,
                y_flip_mask,
                diag_flip_mask,
                tiles,
            } => {
                let Some(ts_id) = layer.tileset_index else {
                    continue;
                };
                let Some(tileset) = file.tilesets.iter().find(|ts| ts.id == ts_id) else {
                    return Err(format!(
                        "tilemap layer '{}' references missing tileset {ts_id}",
                        layer.name
                    ));
                };
                let grid = TilemapGrid {
                    width_tiles: *width_tiles,
                    height_tiles: *height_tiles,
                    tile_id_mask: *tile_id_mask,
                    x_flip_mask: *x_flip_mask,
                    y_flip_mask: *y_flip_mask,
                    diag_flip_mask: *diag_flip_mask,
                    tiles,
                };
                composite_tilemap_cel(file, canvas, style, grid, tileset)?;
            }
            AsepriteCelContent::Linked { .. } => {
                return Err("linked cel remained unresolved".to_string());
            }
        }
    }

    Ok(())
}

fn resolve_cel_content<'a>(
    file: &'a AsepriteFile,
    frame_index: usize,
    cel: &'a AsepriteCel,
) -> Result<&'a AsepriteCel, String> {
    let mut current = cel;
    let mut current_frame = frame_index;
    for _ in 0..=file.frames.len() {
        match current.content {
            AsepriteCelContent::Linked { target_frame } => {
                let target = usize::from(target_frame);
                if target >= current_frame || target >= file.frames.len() {
                    return Err(format!(
                        "linked cel at frame {current_frame} on layer {} points to invalid frame {target}",
                        current.layer_index
                    ));
                }
                let target_cel = file.frames[target]
                    .cels
                    .iter()
                    .find(|candidate| candidate.layer_index == current.layer_index)
                    .ok_or_else(|| {
                        format!(
                            "linked cel at frame {current_frame} on layer {} points to empty frame {target}",
                            current.layer_index
                        )
                    })?;
                current = target_cel;
                current_frame = target;
            }
            _ => return Ok(current),
        }
    }
    Err("linked cel cycle detected".to_string())
}

fn composite_pixel_cel(
    file: &AsepriteFile,
    canvas: &mut FrameCanvas,
    style: CelDrawStyle,
    size: [u16; 2],
    raw: &[u8],
) -> Result<(), String> {
    let cel_w = i64::from(size[0]);
    let cel_h = i64::from(size[1]);
    if cel_w <= 0 || cel_h <= 0 {
        return Ok(());
    }
    let cw = i64::from(file.width);
    let ch = i64::from(file.height);
    let ox = i64::from(style.origin[0]);
    let oy = i64::from(style.origin[1]);
    let ix0 = ox.max(0);
    let iy0 = oy.max(0);
    let ix1 = (ox + cel_w).min(cw);
    let iy1 = (oy + cel_h).min(ch);
    if ix0 >= ix1 || iy0 >= iy1 {
        return Ok(());
    }

    let dst_buf = canvas.prepare_region([ix0 as u32, iy0 as u32], [(ix1 - 1) as u32, (iy1 - 1) as u32])?;
    let canvas_w = usize::from(file.width);
    let cel_w_usize = cel_w as usize;
    let bpp = file.color_depth.bytes_per_pixel();
    let sy_start = (iy0 - oy) as usize;
    let sy_end = (iy1 - oy) as usize;
    let sx_start = (ix0 - ox) as usize;
    let sx_end = (ix1 - ox) as usize;

    for sy in sy_start..sy_end {
        let dy_usize = (oy + sy as i64) as usize;
        for sx in sx_start..sx_end {
            let dx_usize = (ox + sx as i64) as usize;
            let src_offset = (sy * cel_w_usize + sx) * bpp;
            let src = decode_pixel(
                file.color_depth,
                &raw[src_offset..src_offset + bpp],
                &file.palette,
                file.transparent_index,
                style.is_background,
            );
            let src_a = mul_unorm8(src[3], style.opacity);
            if src_a == 0 {
                continue;
            }
            let dst_offset = (dy_usize * canvas_w + dx_usize) * 4;
            let dst = [
                dst_buf[dst_offset],
                dst_buf[dst_offset + 1],
                dst_buf[dst_offset + 2],
                dst_buf[dst_offset + 3],
            ];
            let out = blend_pixel(dst, [src[0], src[1], src[2], src_a], style.blend_mode);
            dst_buf[dst_offset..dst_offset + 4].copy_from_slice(&out);
        }
    }
    Ok(())
}

fn composite_tilemap_cel(
    file: &AsepriteFile,
    canvas: &mut FrameCanvas,
    style: CelDrawStyle,
    grid: TilemapGrid<'_>,
    tileset: &AsepriteTileset,
) -> Result<(), String> {
    let tw = i64::from(tileset.tile_width);
    let th = i64::from(tileset.tile_height);
    let wt = i64::from(grid.width_tiles);
    let ht = i64::from(grid.height_tiles);
    if tw <= 0 || th <= 0 || wt <= 0 || ht <= 0 || tileset.pixels.is_empty() {
        return Ok(());
    }

    let cw = i64::from(file.width);
    let ch = i64::from(file.height);
    let ox = i64::from(style.origin[0]);
    let oy = i64::from(style.origin[1]);
    let ix0 = ox.max(0);
    let iy0 = oy.max(0);
    let ix1 = (ox + wt * tw).min(cw);
    let iy1 = (oy + ht * th).min(ch);
    if ix0 >= ix1 || iy0 >= iy1 {
        return Ok(());
    }

    let tx_start = ((ix0 - ox) / tw) as usize;
    let tx_end = (((ix1 - ox + tw - 1) / tw) as usize).min(wt as usize);
    let ty_start = ((iy0 - oy) / th) as usize;
    let ty_end = (((iy1 - oy + th - 1) / th) as usize).min(ht as usize);

    let dst_buf = canvas.prepare_region([ix0 as u32, iy0 as u32], [(ix1 - 1) as u32, (iy1 - 1) as u32])?;
    let tw_usize = tw as usize;
    let th_usize = th as usize;
    let wt_usize = wt as usize;
    let bpp = file.color_depth.bytes_per_pixel();
    let tile_byte_len = tw_usize * th_usize * bpp;
    let canvas_w = usize::from(file.width);

    for ty in ty_start..ty_end {
        let base_dy = oy + (ty as i64) * th;
        let py_start = (-base_dy).max(0) as usize;
        let py_end = (ch - base_dy).clamp(0, th) as usize;
        for tx in tx_start..tx_end {
            let Some(&entry) = grid.tiles.get(ty * wt_usize + tx) else {
                continue;
            };
            let raw_id = entry & grid.tile_id_mask;
            if raw_id == 0 {
                continue;
            }
            let tile_idx = raw_id as usize;
            let Some(tile_start) = tile_idx.checked_mul(tile_byte_len) else {
                continue;
            };
            let Some(tile_end) = tile_start.checked_add(tile_byte_len) else {
                continue;
            };
            let Some(tile_slice) = tileset.pixels.get(tile_start..tile_end) else {
                continue;
            };
            let mut flags = 0u8;
            if grid.x_flip_mask != 0 && (entry & grid.x_flip_mask) != 0 {
                flags |= TILE_FLIP_X;
            }
            if grid.y_flip_mask != 0 && (entry & grid.y_flip_mask) != 0 {
                flags |= TILE_FLIP_Y;
            }
            if grid.diag_flip_mask != 0 && (entry & grid.diag_flip_mask) != 0 {
                flags |= TILE_FLIP_DIAGONAL;
            }

            let base_dx = ox + (tx as i64) * tw;
            let px_start = (-base_dx).max(0) as usize;
            let px_end = (cw - base_dx).clamp(0, tw) as usize;
            for py in py_start..py_end {
                let dy_usize = (base_dy + py as i64) as usize;
                for px in px_start..px_end {
                    let dx_usize = (base_dx + px as i64) as usize;
                    let (sx, sy) = sample_tile_coords(px, py, tw_usize, th_usize, flags);
                    if sx >= tw_usize || sy >= th_usize {
                        continue;
                    }
                    let src_off = (sy * tw_usize + sx) * bpp;
                    let src = decode_pixel(
                        file.color_depth,
                        &tile_slice[src_off..src_off + bpp],
                        &file.palette,
                        file.transparent_index,
                        style.is_background,
                    );
                    let src_a = mul_unorm8(src[3], style.opacity);
                    if src_a == 0 {
                        continue;
                    }
                    let dst_off = (dy_usize * canvas_w + dx_usize) * 4;
                    let dst = [
                        dst_buf[dst_off],
                        dst_buf[dst_off + 1],
                        dst_buf[dst_off + 2],
                        dst_buf[dst_off + 3],
                    ];
                    let out = blend_pixel(dst, [src[0], src[1], src[2], src_a], style.blend_mode);
                    dst_buf[dst_off..dst_off + 4].copy_from_slice(&out);
                }
            }
        }
    }
    Ok(())
}

fn sample_tile_coords(px: usize, py: usize, tw: usize, th: usize, flags: u8) -> (usize, usize) {
    let mut x = if (flags & TILE_FLIP_X) != 0 { tw - 1 - px } else { px };
    let mut y = if (flags & TILE_FLIP_Y) != 0 { th - 1 - py } else { py };
    if (flags & TILE_FLIP_DIAGONAL) != 0 {
        std::mem::swap(&mut x, &mut y);
    }
    (x, y)
}

fn decode_pixel(
    depth: AsepriteColorDepth,
    bytes: &[u8],
    palette: &[[u8; 4]; 256],
    transparent_index: u8,
    is_background: bool,
) -> [u8; 4] {
    match depth {
        AsepriteColorDepth::Rgba => [bytes[0], bytes[1], bytes[2], bytes[3]],
        AsepriteColorDepth::Grayscale => [bytes[0], bytes[0], bytes[0], bytes[1]],
        AsepriteColorDepth::Indexed => {
            let idx = bytes[0];
            if !is_background && idx == transparent_index {
                [0, 0, 0, 0]
            } else {
                palette[usize::from(idx)]
            }
        }
    }
}

#[inline]
fn mul_unorm8(a: u8, b: u8) -> u8 {
    let t = u32::from(a) * u32::from(b) + 0x80;
    (((t >> 8) + t) >> 8) as u8
}

fn blend_pixel(backdrop: [u8; 4], src: [u8; 4], mode: AsepriteBlendMode) -> [u8; 4] {
    if backdrop[3] == 0 {
        return src;
    }
    let b = [
        f32::from(backdrop[0]) / 255.0,
        f32::from(backdrop[1]) / 255.0,
        f32::from(backdrop[2]) / 255.0,
    ];
    let s = [
        f32::from(src[0]) / 255.0,
        f32::from(src[1]) / 255.0,
        f32::from(src[2]) / 255.0,
    ];
    let ba = f32::from(backdrop[3]) / 255.0;
    let sa = f32::from(src[3]) / 255.0;

    let blended = match mode {
        AsepriteBlendMode::Normal => s,
        AsepriteBlendMode::Multiply => each3(b, s, |cb, cs| cb * cs),
        AsepriteBlendMode::Screen => each3(b, s, |cb, cs| cb + cs - cb * cs),
        AsepriteBlendMode::Overlay => each3(b, s, hard_light_swapped),
        AsepriteBlendMode::Darken => each3(b, s, f32::min),
        AsepriteBlendMode::Lighten => each3(b, s, f32::max),
        AsepriteBlendMode::ColorDodge => each3(b, s, |cb, cs| {
            if cb == 0.0 {
                0.0
            } else if cs >= 1.0 {
                1.0
            } else {
                (cb / (1.0 - cs)).min(1.0)
            }
        }),
        AsepriteBlendMode::ColorBurn => each3(b, s, |cb, cs| {
            if cb >= 1.0 {
                1.0
            } else if cs <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - cb) / cs).min(1.0)
            }
        }),
        AsepriteBlendMode::HardLight => each3(b, s, |cb, cs| hard_light_swapped(cs, cb)),
        AsepriteBlendMode::SoftLight => each3(b, s, soft_light),
        AsepriteBlendMode::Difference => each3(b, s, |cb, cs| (cb - cs).abs()),
        AsepriteBlendMode::Exclusion => each3(b, s, |cb, cs| cb + cs - 2.0 * cb * cs),
        AsepriteBlendMode::Addition => each3(b, s, |cb, cs| (cb + cs).min(1.0)),
        AsepriteBlendMode::Subtract => each3(b, s, |cb, cs| (cb - cs).max(0.0)),
        AsepriteBlendMode::Divide => each3(b, s, |cb, cs| {
            if cb == 0.0 {
                0.0
            } else if cs <= 0.0 {
                1.0
            } else {
                (cb / cs).min(1.0)
            }
        }),
        AsepriteBlendMode::Hue => set_lum(set_sat(s, sat(b)), lum(b)),
        AsepriteBlendMode::Saturation => set_lum(set_sat(b, sat(s)), lum(b)),
        AsepriteBlendMode::Color => set_lum(s, lum(b)),
        AsepriteBlendMode::Luminosity => set_lum(b, lum(s)),
    };

    let oa = sa + ba * (1.0 - sa);
    if oa <= 0.0 {
        return [0, 0, 0, 0];
    }
    let mut out_rgb = [0u8; 3];
    for c in 0..3 {
        let cr = (1.0 - ba) * s[c] + ba * blended[c];
        let co = (sa * cr + ba * (1.0 - sa) * b[c]) / oa;
        out_rgb[c] = (co.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    }
    let out_a = (oa.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    [out_rgb[0], out_rgb[1], out_rgb[2], out_a]
}

#[inline]
fn each3(a: [f32; 3], b: [f32; 3], f: impl Fn(f32, f32) -> f32) -> [f32; 3] {
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

#[inline]
fn hard_light_swapped(cb: f32, cs: f32) -> f32 {
    if cb <= 0.5 {
        2.0 * cb * cs
    } else {
        1.0 - 2.0 * (1.0 - cb) * (1.0 - cs)
    }
}

#[inline]
fn soft_light(cb: f32, cs: f32) -> f32 {
    if cs <= 0.5 {
        cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb)
    } else {
        let d = if cb <= 0.25 {
            ((16.0 * cb - 12.0) * cb + 4.0) * cb
        } else {
            cb.sqrt()
        };
        cb + (2.0 * cs - 1.0) * (d - cb)
    }
}

#[inline]
fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn clip_color(mut c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    if n < 0.0 && (l - n) > f32::EPSILON {
        for ch in &mut c {
            *ch = l + ((*ch - l) * l) / (l - n);
        }
    }
    if x > 1.0 && (x - l) > f32::EPSILON {
        for ch in &mut c {
            *ch = l + ((*ch - l) * (1.0 - l)) / (x - l);
        }
    }
    [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0)]
}

fn set_lum(c: [f32; 3], target_lum: f32) -> [f32; 3] {
    let d = target_lum - lum(c);
    clip_color([c[0] + d, c[1] + d, c[2] + d])
}

#[inline]
fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_sat(mut c: [f32; 3], s: f32) -> [f32; 3] {
    let mut order = [0usize, 1, 2];
    order.sort_by(|&a, &b| c[a].total_cmp(&c[b]));
    let (min_i, mid_i, max_i) = (order[0], order[1], order[2]);
    if c[max_i] > c[min_i] {
        c[mid_i] = ((c[mid_i] - c[min_i]) * s) / (c[max_i] - c[min_i]);
        c[max_i] = s;
    } else {
        c[mid_i] = 0.0;
        c[max_i] = 0.0;
    }
    c[min_i] = 0.0;
    c
}
