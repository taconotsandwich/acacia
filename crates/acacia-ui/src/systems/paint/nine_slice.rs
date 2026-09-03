use super::*;

pub(super) fn resolve_lp(lp: &LengthPercentage, reference: f32) -> f32 {
    match lp {
        LengthPercentage::Px(px) => *px,
        LengthPercentage::Percent(pct) => reference * pct / 100.0,
    }
}

/// Resolve a single `border-image-width` side to a destination length in pixels.
///
/// `auto` uses the slice's intrinsic size: pixel slices resolve to their pixel
/// value, while percent slices — whose intrinsic size needs the source image's
/// natural pixel size, unknown at paint time — fall back to the element's
/// `border-width` for that side.
fn resolve_border_image_width(
    width: BorderImageWidthValue,
    slice: BorderImageSliceValue,
    border_width: &LengthPercentage,
    axis_len: f32,
) -> f32 {
    let bw = resolve_lp(border_width, axis_len).max(0.0);
    match width {
        BorderImageWidthValue::Px(px) => px.max(0.0),
        BorderImageWidthValue::Number(n) => (n * bw).max(0.0),
        BorderImageWidthValue::Auto => match slice {
            BorderImageSliceValue::Number(px) => px.max(0.0),
            BorderImageSliceValue::Percent(_) => bw,
        },
    }
}

/// Shrink a pair of opposite edge widths so their sum does not exceed `len`,
/// scaling both by one factor (the CSS border-image-width reduction rule).
fn shrink_pair(a: f32, b: f32, len: f32) -> (f32, f32) {
    let a = a.max(0.0);
    let b = b.max(0.0);
    let sum = a + b;
    if sum > len && sum > 0.0 {
        let f = len / sum;
        (a * f, b * f)
    } else {
        (a, b)
    }
}

/// Build the nine destination quads and source descriptor for a border image.
///
/// The nine quads are emitted in row-major order (top-left … bottom-right) with
/// final destination rects; the center is zero-sized unless `fill` is set. UV
/// sub-rects are placeholders here and finalized at GPU upload.
pub(in crate::systems) fn build_nine_slice(
    bi: &BorderImage,
    style: &ComputedStyle,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    opacity: f32,
) -> NineSliceGeometry {
    // Destination edge widths (px), reduced so opposite edges never overlap.
    let dt = resolve_border_image_width(bi.width.top, bi.slice.top, &style.border_width.top, h);
    let dr =
        resolve_border_image_width(bi.width.right, bi.slice.right, &style.border_width.right, w);
    let db = resolve_border_image_width(
        bi.width.bottom,
        bi.slice.bottom,
        &style.border_width.bottom,
        h,
    );
    let dl = resolve_border_image_width(bi.width.left, bi.slice.left, &style.border_width.left, w);
    let (dt, db) = shrink_pair(dt, db, h);
    let (dl, dr) = shrink_pair(dl, dr, w);

    // Column/row boundaries in destination space.
    let xs = [x, x + dl, x + w - dr, x + w];
    let ys = [y, y + dt, y + h - db, y + h];
    let color = [1.0, 1.0, 1.0, opacity];

    let mut quads = [UiTextInstance {
        position: [0.0, 0.0],
        size: [0.0, 0.0],
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        color,
    }; 9];
    for row in 0..3 {
        for col in 0..3 {
            let i = row * 3 + col;
            let is_center = row == 1 && col == 1;
            let pw = (xs[col + 1] - xs[col]).max(0.0);
            let ph = (ys[row + 1] - ys[row]).max(0.0);
            let (sw, sh) = if is_center && !bi.fill {
                (0.0, 0.0)
            } else {
                (pw, ph)
            };
            quads[i] = UiTextInstance {
                position: [xs[col], ys[row]],
                size: [sw, sh],
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                color,
            };
        }
    }

    let slice_val = |s: BorderImageSliceValue| match s {
        BorderImageSliceValue::Number(px) => (px, false),
        BorderImageSliceValue::Percent(pct) => (pct, true),
    };
    let (t_v, t_p) = slice_val(bi.slice.top);
    let (r_v, r_p) = slice_val(bi.slice.right);
    let (b_v, b_p) = slice_val(bi.slice.bottom);
    let (l_v, l_p) = slice_val(bi.slice.left);

    NineSliceGeometry {
        key: bi.source.clone(),
        source: NineSliceSource {
            slices: [t_v, r_v, b_v, l_v],
            percent: [t_p, r_p, b_p, l_p],
        },
        sampler: ui_image_sampler(style.image_rendering),
        quads,
    }
}
