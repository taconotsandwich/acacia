pub(super) fn scale_scissor_to_target_rect(
    [x, y, w, h]: [f32; 4],
    [target_x, target_y, target_width, target_height]: [i32; 4],
    render_target: Option<[u32; 4]>,
    layout_size: [f32; 2],
) -> Option<[u32; 4]> {
    if target_width <= 0 || target_height <= 0 {
        return None;
    }
    let layout_width = layout_size[0].max(1.0);
    let layout_height = layout_size[1].max(1.0);
    let scale_x = target_width as f32 / layout_width;
    let scale_y = target_height as f32 / layout_height;
    let sx = target_x as f32 + x as f32 * scale_x;
    let sy = target_y as f32 + y as f32 * scale_y;
    let sw = w as f32 * scale_x;
    let sh = h as f32 * scale_y;
    clamp_float_rect_to_render_target(sx, sy, sw, sh, render_target)
}

pub(super) fn clamp_screen_rect_to_render_target(
    [x, y, w, h]: [i32; 4],
    render_target: Option<[u32; 4]>,
) -> Option<[u32; 4]> {
    clamp_float_rect_to_render_target(x as f32, y as f32, w as f32, h as f32, render_target)
}

/// The rectangle a clip scissors to, in the pixels of the pass drawing it.
///
/// An isolated layer draws its own batches into a surface that begins at the
/// layer's bounds, and the clips those batches name are still stated in canvas
/// pixels, so the scissor is the clip moved back by that origin. `origin` is
/// zero for anything drawn straight onto a canvas, which is the case the fast
/// path below is for.
pub(super) fn clamp_scissor_to_render_target(
    [x, y, w, h]: [f32; 4],
    origin: [f32; 2],
    scale: [f32; 2],
    render_target: Option<[u32; 4]>,
) -> Option<[u32; 4]> {
    clamp_float_rect_to_render_target(
        (x - origin[0]) * scale[0],
        (y - origin[1]) * scale[1],
        w * scale[0],
        h * scale[1],
        render_target,
    )
}

pub(super) fn clamp_float_rect_to_render_target(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    render_target: Option<[u32; 4]>,
) -> Option<[u32; 4]> {
    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0
    {
        return None;
    }
    let Some([target_x, target_y, target_width, target_height]) = render_target else {
        let left = x.floor().max(0.0);
        let top = y.floor().max(0.0);
        let right = (x + w).ceil().max(0.0);
        let bottom = (y + h).ceil().max(0.0);
        if right <= left || bottom <= top {
            return None;
        }
        return Some([
            left as u32,
            top as u32,
            (right - left) as u32,
            (bottom - top) as u32,
        ]);
    };
    if target_width == 0 || target_height == 0 {
        return None;
    }
    let target_left = target_x as f32;
    let target_top = target_y as f32;
    let target_right = target_left + target_width as f32;
    let target_bottom = target_top + target_height as f32;
    let left = x.floor().max(target_left);
    let top = y.floor().max(target_top);
    let right = (x + w).ceil().min(target_right);
    let bottom = (y + h).ceil().min(target_bottom);
    if right <= left || bottom <= top {
        return None;
    }
    Some([
        left as u32,
        top as u32,
        (right - left) as u32,
        (bottom - top) as u32,
    ])
}
