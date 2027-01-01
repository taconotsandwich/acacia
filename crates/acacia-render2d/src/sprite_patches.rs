//! 9-slice (`Sliced`) and `Tiled` sub-quad patch decomposition plus effective
//! per-renderer size and sampler filter helpers.

use acacia_core::engine::ToGlam;
use acacia_core::{FilterMode, Vector4};
use glam::Vec2;

use crate::render_feature::sprite_size_world;
use crate::renderer::{SpriteDrawMode, SpriteFilterMode, SpriteRenderer};
use crate::sprite_asset::{Sprite, TextureAtlas};

/// Maximum number of sub-quads emitted per parallax copy for a single
/// [`SpriteDrawMode::Tiled`] sprite.
pub const MAX_TILED_SPRITE_QUADS: usize = 1024;

/// One local sub-quad of a `Sliced` or `Tiled` sprite before applying the
/// entity's transform and pivot.
///
/// `local_min`..`local_max` lie in `[0, size.x] x [0, size.y]` (+Y up).
/// `uv_min`..`uv_max` lie inside the sprite's atlas region (+V down, top to bottom).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SpritePatch {
    pub local_min: Vec2,
    pub local_max: Vec2,
    pub uv_min: Vec2,
    pub uv_max: Vec2,
}

/// Resolve the effective sampler filter mode for `renderer` drawing from `atlas`.
#[inline]
pub(crate) const fn effective_filter_mode(renderer: &SpriteRenderer, atlas: &TextureAtlas) -> FilterMode {
    resolve_slot_filter_mode(renderer.filter_mode(), atlas.filter_mode)
}

/// Resolve a slot's stored [`SpriteFilterMode`] against its atlas's baked [`FilterMode`].
#[inline]
pub(crate) const fn resolve_slot_filter_mode(override_mode: SpriteFilterMode, atlas_filter: FilterMode) -> FilterMode {
    match override_mode {
        SpriteFilterMode::Atlas => atlas_filter,
        SpriteFilterMode::Nearest => FilterMode::Nearest,
        SpriteFilterMode::Linear => FilterMode::Linear,
    }
}

/// Effective drawn world-unit bounds of `renderer`: natural sprite size in
/// `Simple` mode, or `renderer.size()` in `Sliced` and `Tiled` modes.
#[inline]
pub(crate) fn effective_sprite_size_world(renderer: &SpriteRenderer, sprite: &Sprite) -> Vec2 {
    match renderer.draw_mode() {
        SpriteDrawMode::Simple => sprite_size_world(sprite),
        SpriteDrawMode::Sliced | SpriteDrawMode::Tiled => renderer.size().to_glam(),
    }
}

/// Compose the 2x3 row-major affine for one sub-quad covering `patch_min..patch_max`
/// within `[0, target_size.x] x [0, target_size.y]` anchored at normalized `pivot`.
///
/// The returned affine maps unit-quad `corner in [0, 1]^2` with shader `pivot = (0, 0)`
/// to the exact same world position as `T(position) * R(rotation) * S(scale) * (local - pivot * target_size)`.
#[inline]
pub(crate) fn compose_patch_affine(
    position: Vec2,
    rotation: f32,
    scale: Vec2,
    target_size: Vec2,
    pivot: Vec2,
    patch_min: Vec2,
    patch_max: Vec2,
) -> ([f32; 3], [f32; 3]) {
    let cos_r = rotation.cos();
    let sin_r = rotation.sin();
    let dx = (patch_min.x - pivot.x * target_size.x) * scale.x;
    let dy = (patch_min.y - pivot.y * target_size.y) * scale.y;
    let ox = position.x + cos_r * dx - sin_r * dy;
    let oy = position.y + sin_r * dx + cos_r * dy;
    let sx = scale.x * (patch_max.x - patch_min.x);
    let sy = scale.y * (patch_max.y - patch_min.y);
    ([cos_r * sx, -sin_r * sy, ox], [sin_r * sx, cos_r * sy, oy])
}

#[inline]
fn sanitize_border(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

/// Compute ceil(span / tile) in f64 while snapping values within 1e-6 above an
/// exact integer down to avoid emitting microscopic floating-point sliver tiles.
fn tiled_axis_count(span: f32, tile: f32) -> f64 {
    if span <= 0.0 || tile <= 0.0 {
        return 0.0;
    }
    let ratio = f64::from(span) / f64::from(tile);
    if !ratio.is_finite() {
        return f64::INFINITY;
    }
    let floor = ratio.floor();
    if floor >= 1.0 && (ratio - floor) <= 1e-6 {
        floor
    } else {
        ratio.ceil().max(1.0)
    }
}

/// Clamp `(fixed_x + raw_nx) * (fixed_y + raw_ny)` into `budget` deterministically,
/// preserving corner/border slots (`fixed_x`, `fixed_y`) and returning `(nx_tiles, ny_tiles, clamped)`.
fn clamp_tiled_counts(fixed_x: usize, fixed_y: usize, raw_nx: f64, raw_ny: f64, budget: usize) -> (usize, usize, bool) {
    let raw_total_x = fixed_x as f64 + raw_nx;
    let raw_total_y = fixed_y as f64 + raw_ny;
    if raw_total_x <= 0.0 || raw_total_y <= 0.0 {
        return (0, 0, false);
    }
    let budget_f = budget as f64;
    let clamped = !raw_total_x.is_finite() || !raw_total_y.is_finite() || (raw_total_x * raw_total_y) > budget_f;
    if !clamped {
        return (raw_nx as usize, raw_ny as usize, false);
    }
    let min_x = fixed_x.max(1);
    let min_y = fixed_y.max(1);
    let tx = if raw_total_x.is_nan() {
        min_x as f64
    } else {
        raw_total_x.clamp(min_x as f64, budget_f)
    };
    let ty = if raw_total_y.is_nan() {
        min_y as f64
    } else {
        raw_total_y.clamp(min_y as f64, budget_f)
    };
    let side = (budget_f.sqrt().floor() as usize).max(1);
    let (cap_x, cap_y) = if (ty as usize) <= side {
        let cy = (ty as usize).max(min_y);
        let cx = (budget / cy).min(tx as usize).max(fixed_x);
        (cx, cy)
    } else if (tx as usize) <= side {
        let cx = (tx as usize).max(min_x);
        let cy = (budget / cx).min(ty as usize).max(fixed_y);
        (cx, cy)
    } else {
        let scale = (budget_f / (tx * ty)).sqrt();
        let max_x = (budget / min_y).max(min_x);
        let cx = ((tx * scale).floor() as usize).clamp(min_x, max_x);
        let cy = (budget / cx).clamp(fixed_y, ty as usize);
        (cx, cy)
    };
    (cap_x.saturating_sub(fixed_x), cap_y.saturating_sub(fixed_y), true)
}

struct AxisSpan {
    min: f32,
    max: f32,
    uv0: f32,
    uv1: f32,
}

/// Decompose a [`SpriteDrawMode::Sliced`] or [`SpriteDrawMode::Tiled`] sprite into
/// non-zero-area sub-quads written into `out`.
///
/// Returns `true` when `Tiled` exceeded [`MAX_TILED_SPRITE_QUADS`] and was clamped.
pub(crate) fn build_sprite_patches(
    sprite: &Sprite,
    atlas: &TextureAtlas,
    draw_mode: SpriteDrawMode,
    target_size: Vec2,
    flip_x: bool,
    flip_y: bool,
    out: &mut Vec<SpritePatch>,
) -> bool {
    out.clear();
    let rect = sprite.rect;
    let rect_w = rect.width().max(0.0);
    let rect_h = rect.height().max(0.0);
    if !target_size.is_finite() || target_size.x <= 0.0 || target_size.y <= 0.0 || rect_w <= 0.0 || rect_h <= 0.0 {
        return false;
    }

    let aw = atlas.width.max(1) as f32;
    let ah = atlas.height.max(1) as f32;
    let u_min = rect.min().x / aw;
    let u_max = rect.max().x / aw;
    let v_min = rect.min().y / ah;
    let v_max = rect.max().y / ah;

    let raw_border = sprite.border.unwrap_or(Vector4::ZERO);
    let mut left_px = sanitize_border(raw_border.x);
    let mut bottom_px = sanitize_border(raw_border.y);
    let mut right_px = sanitize_border(raw_border.z);
    let mut top_px = sanitize_border(raw_border.w);

    if left_px + right_px > rect_w {
        let s = rect_w / (left_px + right_px);
        left_px *= s;
        right_px *= s;
    }
    if bottom_px + top_px > rect_h {
        let s = rect_h / (bottom_px + top_px);
        bottom_px *= s;
        top_px *= s;
    }

    let has_border = left_px > 0.0 || right_px > 0.0 || bottom_px > 0.0 || top_px > 0.0;
    if draw_mode == SpriteDrawMode::Sliced && !has_border {
        out.push(SpritePatch {
            local_min: Vec2::ZERO,
            local_max: target_size,
            uv_min: Vec2::new(u_min, v_min),
            uv_max: Vec2::new(u_max, v_max),
        });
        return false;
    }

    let ppu = sprite.pixels_per_unit.max(f32::EPSILON);
    let bl = left_px / ppu;
    let br = right_px / ppu;
    let bb = bottom_px / ppu;
    let bt = top_px / ppu;
    let center_src_w = ((rect_w - left_px - right_px) / ppu).max(0.0);
    let center_src_h = ((rect_h - bottom_px - top_px) / ppu).max(0.0);

    let (dl, d_mid_x, dr) = if bl + br > target_size.x {
        let s = target_size.x / (bl + br);
        (bl * s, 0.0, br * s)
    } else {
        (bl, (target_size.x - bl - br).max(0.0), br)
    };
    let (db, d_mid_y, dt) = if bb + bt > target_size.y {
        let s = target_size.y / (bb + bt);
        (bb * s, 0.0, bt * s)
    } else {
        (bb, (target_size.y - bb - bt).max(0.0), bt)
    };

    let u0 = u_min;
    let u1 = (rect.min().x + left_px) / aw;
    let u2 = (rect.max().x - right_px) / aw;
    let u3 = u_max;

    // Atlas V runs top (v_top_0 = v_min) to bottom (v_bot_3 = v_max).
    let v_top_0 = v_min;
    let v_top_1 = (rect.min().y + top_px) / ah;
    let v_bot_2 = (rect.max().y - bottom_px) / ah;
    let v_bot_3 = v_max;

    let mut x_spans = Vec::new();
    let mut y_spans = Vec::new();
    let mut clamped = false;

    match draw_mode {
        SpriteDrawMode::Simple => {
            out.push(SpritePatch {
                local_min: Vec2::ZERO,
                local_max: target_size,
                uv_min: Vec2::new(u_min, v_min),
                uv_max: Vec2::new(u_max, v_max),
            });
            return false;
        }
        SpriteDrawMode::Sliced => {
            if dl > 0.0 && left_px > 0.0 {
                x_spans.push(AxisSpan {
                    min: 0.0,
                    max: dl,
                    uv0: u0,
                    uv1: u1,
                });
            }
            if d_mid_x > 0.0 && center_src_w > 0.0 {
                x_spans.push(AxisSpan {
                    min: dl,
                    max: dl + d_mid_x,
                    uv0: u1,
                    uv1: u2,
                });
            }
            if dr > 0.0 && right_px > 0.0 {
                x_spans.push(AxisSpan {
                    min: dl + d_mid_x,
                    max: target_size.x,
                    uv0: u2,
                    uv1: u3,
                });
            }

            if db > 0.0 && bottom_px > 0.0 {
                y_spans.push(AxisSpan {
                    min: 0.0,
                    max: db,
                    uv0: v_bot_2,
                    uv1: v_bot_3,
                });
            }
            if d_mid_y > 0.0 && center_src_h > 0.0 {
                y_spans.push(AxisSpan {
                    min: db,
                    max: db + d_mid_y,
                    uv0: v_top_1,
                    uv1: v_bot_2,
                });
            }
            if dt > 0.0 && top_px > 0.0 {
                y_spans.push(AxisSpan {
                    min: db + d_mid_y,
                    max: target_size.y,
                    uv0: v_top_0,
                    uv1: v_top_1,
                });
            }
        }
        SpriteDrawMode::Tiled => {
            let has_left = dl > 0.0 && left_px > 0.0;
            let has_right = dr > 0.0 && right_px > 0.0;
            let has_bottom = db > 0.0 && bottom_px > 0.0;
            let has_top = dt > 0.0 && top_px > 0.0;
            let fixed_x = usize::from(has_left) + usize::from(has_right);
            let fixed_y = usize::from(has_bottom) + usize::from(has_top);

            let raw_nx = tiled_axis_count(d_mid_x, center_src_w);
            let raw_ny = tiled_axis_count(d_mid_y, center_src_h);
            let (nx_tiles, ny_tiles, was_clamped) =
                clamp_tiled_counts(fixed_x, fixed_y, raw_nx, raw_ny, MAX_TILED_SPRITE_QUADS);
            clamped = was_clamped;

            x_spans.reserve(fixed_x + nx_tiles);
            y_spans.reserve(fixed_y + ny_tiles);

            if has_left {
                x_spans.push(AxisSpan {
                    min: 0.0,
                    max: dl,
                    uv0: u0,
                    uv1: u1,
                });
            }
            let x_mid_end = dl + d_mid_x;
            for ix in 0..nx_tiles {
                let x0 = dl + (ix as f32) * center_src_w;
                let x1 = (x0 + center_src_w).min(x_mid_end);
                if x1 <= x0 {
                    break;
                }
                let frac = ((x1 - x0) / center_src_w).clamp(0.0, 1.0);
                let seg_u1 = u1 + frac * (u2 - u1);
                x_spans.push(AxisSpan {
                    min: x0,
                    max: x1,
                    uv0: u1,
                    uv1: seg_u1,
                });
            }
            if has_right {
                x_spans.push(AxisSpan {
                    min: x_mid_end,
                    max: target_size.x,
                    uv0: u2,
                    uv1: u3,
                });
            }

            if has_bottom {
                y_spans.push(AxisSpan {
                    min: 0.0,
                    max: db,
                    uv0: v_bot_2,
                    uv1: v_bot_3,
                });
            }
            let y_mid_end = db + d_mid_y;
            for iy in 0..ny_tiles {
                let y0 = db + (iy as f32) * center_src_h;
                let y1 = (y0 + center_src_h).min(y_mid_end);
                if y1 <= y0 {
                    break;
                }
                let frac = ((y1 - y0) / center_src_h).clamp(0.0, 1.0);
                // Partial vertical tile anchors at bottom of tile (v_bot_2) and crops upward toward v_top_1.
                let seg_v_top = v_bot_2 - frac * (v_bot_2 - v_top_1);
                y_spans.push(AxisSpan {
                    min: y0,
                    max: y1,
                    uv0: seg_v_top,
                    uv1: v_bot_2,
                });
            }
            if has_top {
                y_spans.push(AxisSpan {
                    min: y_mid_end,
                    max: target_size.y,
                    uv0: v_top_0,
                    uv1: v_top_1,
                });
            }
        }
    }

    out.reserve(x_spans.len() * y_spans.len());
    for y in &y_spans {
        let (ly0, ly1) = if flip_y {
            (target_size.y - y.max, target_size.y - y.min)
        } else {
            (y.min, y.max)
        };
        if ly1 <= ly0 {
            continue;
        }
        for x in &x_spans {
            let (lx0, lx1) = if flip_x {
                (target_size.x - x.max, target_size.x - x.min)
            } else {
                (x.min, x.max)
            };
            if lx1 <= lx0 {
                continue;
            }
            out.push(SpritePatch {
                local_min: Vec2::new(lx0, ly0),
                local_max: Vec2::new(lx1, ly1),
                uv_min: Vec2::new(x.uv0, y.uv0),
                uv_max: Vec2::new(x.uv1, y.uv1),
            });
        }
    }

    clamped
}

#[cfg(test)]
#[path = "tests/sprite_patches/mod.rs"]
mod tests;
