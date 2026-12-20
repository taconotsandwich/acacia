use super::{GlyphFallback, RasterizedGlyph};

/// Logical pixel height at which canonical SDF glyph bitmaps are rasterized.
pub const SDF_CANONICAL_RASTER_SIZE: f32 = 64.0;
/// Spread radius in 1x SDF atlas texels on each side of the glyph outline.
pub const SDF_SPREAD: u32 = 6;
/// Full normalized distance ramp width in atlas texels (`2 * SDF_SPREAD`).
pub const SDF_PX_RANGE: f32 = (SDF_SPREAD * 2) as f32;
/// Supersampling factor used when rasterizing vector outlines before EDT.
pub(super) const SDF_SUPERSAMPLE: u32 = 4;

const EDT_INF: f32 = 1e12;

/// Compute a padded single-channel SDF from a supersampled coverage mask
/// placed at `(left_hi, top_hi)` with dimensions `(w_hi, h_hi)`.
pub(super) fn mask_to_sdf(
    mask: &[u8],
    w_hi: u32,
    h_hi: u32,
    left_hi: i32,
    top_hi: i32,
    fallback: Option<GlyphFallback>,
) -> RasterizedGlyph {
    if w_hi == 0 || h_hi == 0 {
        return RasterizedGlyph {
            data: Vec::new(),
            width: 0,
            height: 0,
            left: 0,
            top: 0,
            raster_size: SDF_CANONICAL_RASTER_SIZE,
            sdf_px_range: SDF_PX_RANGE,
            fallback,
        };
    }

    let s = SDF_SUPERSAMPLE as i32;
    // Pad by one extra texel beyond SDF_SPREAD so the outermost border texel
    // rows/columns sit strictly past SDF_SPREAD (> 6.0 texels) and encode 0.
    let pad = SDF_SPREAD as i32 + 1;
    let left_lo = left_hi.div_euclid(s) - pad;
    let right_lo = (left_hi + w_hi as i32 + s - 1).div_euclid(s) + pad;
    let top_lo = (top_hi + s - 1).div_euclid(s) + pad;
    let bottom_lo = (top_hi - h_hi as i32).div_euclid(s) - pad;

    let out_w = (right_lo - left_lo) as u32;
    let out_h = (top_lo - bottom_lo) as u32;
    let hi_w = (out_w * SDF_SUPERSAMPLE) as usize;
    let hi_h = (out_h * SDF_SUPERSAMPLE) as usize;
    let ox = (left_hi - left_lo * s) as usize;
    let oy = (top_lo * s - top_hi) as usize;

    let total_hi = hi_w * hi_h;
    let mut inside = vec![false; total_hi];
    for my in 0..h_hi as usize {
        for mx in 0..w_hi as usize {
            if mask[my * w_hi as usize + mx] >= 128 {
                inside[(oy + my) * hi_w + (ox + mx)] = true;
            }
        }
    }

    let dist_to_outside = edt_2d(&inside, hi_w, hi_h, false);
    let dist_to_inside = edt_2d(&inside, hi_w, hi_h, true);

    let inv_scale = 1.0 / (SDF_SUPERSAMPLE as f32 * SDF_SUPERSAMPLE as f32 * SDF_SUPERSAMPLE as f32);
    let mut data = vec![0u8; (out_w * out_h) as usize];
    for py in 0..out_h as usize {
        for px in 0..out_w as usize {
            let mut sum_hi = 0.0f32;
            for sy in 0..SDF_SUPERSAMPLE as usize {
                let row_offset = (py * SDF_SUPERSAMPLE as usize + sy) * hi_w + px * SDF_SUPERSAMPLE as usize;
                for sx in 0..SDF_SUPERSAMPLE as usize {
                    let idx = row_offset + sx;
                    let sd_hi = if inside[idx] {
                        (dist_to_outside[idx].sqrt() - 0.5).max(0.0)
                    } else {
                        -(dist_to_inside[idx].sqrt() - 0.5).max(0.0)
                    };
                    sum_hi += sd_hi;
                }
            }
            let sd_texels = sum_hi * inv_scale;
            let normalized = (0.5 + sd_texels / SDF_PX_RANGE).clamp(0.0, 1.0);
            data[py * out_w as usize + px] = (normalized * 255.0).round() as u8;
        }
    }

    RasterizedGlyph {
        data,
        width: out_w,
        height: out_h,
        left: left_lo,
        top: top_lo,
        raster_size: SDF_CANONICAL_RASTER_SIZE,
        sdf_px_range: SDF_PX_RANGE,
        fallback,
    }
}

/// Exact 2D squared Euclidean distance transform (Felzenszwalb & Huttenlocher)
/// to cells where `grid[i] == target`.
pub(super) fn edt_2d(grid: &[bool], width: usize, height: usize, target: bool) -> Vec<f32> {
    let mut temp = vec![EDT_INF; width * height];
    let dim = width.max(height);
    let mut f = vec![0.0f32; dim];
    let mut d = vec![0.0f32; dim];
    let mut v = vec![0usize; dim];
    let mut z = vec![0.0f32; dim + 1];

    // Column pass.
    for x in 0..width {
        for y in 0..height {
            f[y] = if grid[y * width + x] == target { 0.0 } else { EDT_INF };
        }
        edt_1d(&f[..height], &mut d[..height], &mut v[..height], &mut z[..height + 1]);
        for y in 0..height {
            temp[y * width + x] = d[y];
        }
    }

    // Row pass.
    let mut out = vec![EDT_INF; width * height];
    for y in 0..height {
        let row = &temp[y * width..(y + 1) * width];
        edt_1d(row, &mut d[..width], &mut v[..width], &mut z[..width + 1]);
        out[y * width..(y + 1) * width].copy_from_slice(&d[..width]);
    }
    out
}

fn edt_1d(f: &[f32], d: &mut [f32], v: &mut [usize], z: &mut [f32]) {
    let n = f.len();
    if n == 0 {
        return;
    }
    let mut has_seed = f[0] < EDT_INF;
    v[0] = 0;
    z[0] = f32::NEG_INFINITY;
    z[1] = f32::INFINITY;
    let mut k = 0usize;
    for q in 1..n {
        if f[q] >= EDT_INF {
            continue;
        }
        if !has_seed {
            has_seed = true;
            v[0] = q;
            continue;
        }
        let mut s = intersection(f, q, v[k]);
        while s <= z[k] {
            k -= 1;
            s = intersection(f, q, v[k]);
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f32::INFINITY;
    }
    if !has_seed {
        d.fill(EDT_INF);
        return;
    }
    let mut k = 0usize;
    for (q, dst) in d.iter_mut().enumerate() {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let dx = q as f32 - v[k] as f32;
        *dst = dx * dx + f[v[k]];
    }
}

#[inline]
fn intersection(f: &[f32], q: usize, vk: usize) -> f32 {
    let qf = q as f32;
    let vkf = vk as f32;
    ((f[q] + qf * qf) - (f[vk] + vkf * vkf)) / (2.0 * (qf - vkf))
}
