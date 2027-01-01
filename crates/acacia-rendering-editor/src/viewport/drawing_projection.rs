macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_core::Rect;

#[doc(hidden)]
$test_visibility fn screen_rect_from_world_rect(
    view_rect: Rect,
    rect: Rect,
    width: u32,
    height: u32,
) -> Option<[i32; 4]> {
    if width == 0
        || height == 0
        || view_rect.width() <= f32::EPSILON
        || view_rect.height() <= f32::EPSILON
    {
        return None;
    }
    let width_f = width as f32;
    let height_f = height as f32;
    let x0 = (rect.min().x - view_rect.min().x) / view_rect.width() * width_f;
    let x1 = (rect.max().x - view_rect.min().x) / view_rect.width() * width_f;
    let y0 = (view_rect.max().y - rect.max().y) / view_rect.height() * height_f;
    let y1 = (view_rect.max().y - rect.min().y) / view_rect.height() * height_f;
    if !x0.is_finite() || !x1.is_finite() || !y0.is_finite() || !y1.is_finite() {
        return None;
    }

    let left = x0.min(x1).floor();
    let right = x0.max(x1).ceil();
    let top = y0.min(y1).floor();
    let bottom = y0.max(y1).ceil();
    if right <= left || bottom <= top {
        return None;
    }
    Some([
        left as i32,
        top as i32,
        (right - left).max(1.0) as i32,
        (bottom - top).max(1.0) as i32,
    ])
}

#[doc(hidden)]
$test_visibility fn scale_screen_rect(
    [x, y, w, h]: [u32; 4],
    source_width: u32,
    source_height: u32,
    target_width: u32,
    target_height: u32,
) -> [u32; 4] {
    let source_width = source_width.max(1) as f32;
    let source_height = source_height.max(1) as f32;
    let target_width = target_width.max(1) as f32;
    let target_height = target_height.max(1) as f32;
    let left = (x as f32 / source_width * target_width)
        .floor()
        .clamp(0.0, target_width);
    let top = (y as f32 / source_height * target_height)
        .floor()
        .clamp(0.0, target_height);
    let right = ((x.saturating_add(w)) as f32 / source_width * target_width)
        .ceil()
        .clamp(left, target_width);
    let bottom = ((y.saturating_add(h)) as f32 / source_height * target_height)
        .ceil()
        .clamp(top, target_height);
    [
        left as u32,
        top as u32,
        (right - left) as u32,
        (bottom - top) as u32,
    ]
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
