/// Resolution of mip `level` for a `base_resolution`-edge heightmap.
pub fn mip_resolution(base_resolution: u32, level: u32) -> u32 {
    base_resolution.checked_shr(level).unwrap_or(0).max(1)
}

/// Build the level-`level` mip from a row-major `base_resolution × base_resolution`
/// heightmap by box-averaging adjacent 2×2 texel blocks. Returns the
/// raw bytes for that mip level. Format-aware: averages R16Unorm
/// values as `u16` and R32Float values as `f32`.
///
/// Authoring/import code that lacks a pre-computed mip chain uses
/// this to derive one on the fly before encoding a tile. The
/// runtime upload system never calls this directly — it expects the
/// asset to carry mips already.
pub fn downsample_heightmap_mip(
    base: &[u8],
    base_resolution: u32,
    level: u32,
    format: HeightmapFormat,
) -> Vec<u8> {
    if level == 0 {
        return base.to_vec();
    }
    // Walk from level 0 to `level`, halving each pass. Starting from
    // the base every call keeps the surface API simple at the cost of
    // a few extra averaging passes for high mip levels — negligible
    // versus the underlying allocation cost on a 1025² heightmap.
    let mut current = base.to_vec();
    let mut current_res = base_resolution;
    for _ in 0..level {
        let next_res = (current_res / 2).max(1);
        current = downsample_one_level(&current, current_res, next_res, format);
        current_res = next_res;
    }
    current
}

fn downsample_one_level(
    src: &[u8],
    src_res: u32,
    dst_res: u32,
    format: HeightmapFormat,
) -> Vec<u8> {
    let bpt = format.bytes_per_texel();
    let mut out = vec![0u8; (dst_res as usize) * (dst_res as usize) * bpt];
    for y in 0..dst_res {
        for x in 0..dst_res {
            // Source 2x2 footprint, clamped so the last row/col is
            // reused when src_res is odd.
            let sx0 = (x * 2).min(src_res - 1);
            let sx1 = (x * 2 + 1).min(src_res - 1);
            let sy0 = (y * 2).min(src_res - 1);
            let sy1 = (y * 2 + 1).min(src_res - 1);
            match format {
                HeightmapFormat::R16Unorm => {
                    let avg = average_r16(
                        src,
                        src_res,
                        [(sx0, sy0), (sx1, sy0), (sx0, sy1), (sx1, sy1)],
                    );
                    let dst_idx = ((y * dst_res + x) as usize) * 2;
                    out[dst_idx..dst_idx + 2].copy_from_slice(&avg.to_le_bytes());
                }
                HeightmapFormat::R32Float => {
                    let avg = average_r32f(
                        src,
                        src_res,
                        [(sx0, sy0), (sx1, sy0), (sx0, sy1), (sx1, sy1)],
                    );
                    let dst_idx = ((y * dst_res + x) as usize) * 4;
                    out[dst_idx..dst_idx + 4].copy_from_slice(&avg.to_le_bytes());
                }
            }
        }
    }
    out
}

fn average_r16(src: &[u8], res: u32, taps: [(u32, u32); 4]) -> u16 {
    let mut sum: u32 = 0;
    for (x, y) in taps {
        let idx = ((y * res + x) as usize) * 2;
        sum += u16::from_le_bytes([src[idx], src[idx + 1]]) as u32;
    }
    (sum / 4) as u16
}

fn average_r32f(src: &[u8], res: u32, taps: [(u32, u32); 4]) -> f32 {
    let mut sum: f32 = 0.0;
    for (x, y) in taps {
        let idx = ((y * res + x) as usize) * 4;
        sum += f32::from_le_bytes([src[idx], src[idx + 1], src[idx + 2], src[idx + 3]]);
    }
    sum / 4.0
}
