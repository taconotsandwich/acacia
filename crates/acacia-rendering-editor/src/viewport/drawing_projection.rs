macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
#[cfg(feature = "rendering2d")]
use glam::Vec2;
use glam::{Mat4, Vec3};

#[cfg(feature = "rendering2d")]
#[doc(hidden)]
$test_visibility fn world_point_to_screen_2d(
    rect: acacia_render2d::Rect2,
    point: Vec2,
    width: u32,
    height: u32,
) -> Option<(i32, i32)> {
    if width == 0 || height == 0 || rect.width() <= f32::EPSILON || rect.height() <= f32::EPSILON {
        return None;
    }
    let x = ((point.x - rect.min.x) / rect.width() * width as f32).round() as i32;
    let y = ((rect.max.y - point.y) / rect.height() * height as f32).round() as i32;
    Some((x, y))
}

#[cfg(feature = "rendering2d")]
#[doc(hidden)]
$test_visibility fn screen_rect_from_world_rect(
    view_rect: acacia_render2d::Rect2,
    rect: acacia_render2d::Rect2,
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
    let x0 = (rect.min.x - view_rect.min.x) / view_rect.width() * width_f;
    let x1 = (rect.max.x - view_rect.min.x) / view_rect.width() * width_f;
    let y0 = (view_rect.max.y - rect.max.y) / view_rect.height() * height_f;
    let y1 = (view_rect.max.y - rect.min.y) / view_rect.height() * height_f;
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

#[doc(hidden)]
$test_visibility fn project_world_point(
    world: Vec3,
    view_proj: Mat4,
    width: f32,
    height: f32,
) -> Option<(i32, i32)> {
    let point = project_world_point_exact(world, view_proj, width, height)?;
    Some((point[0].round() as i32, point[1].round() as i32))
}

/// Where `world` lands on a `width` by `height` screen, unrounded.
#[doc(hidden)]
$test_visibility fn project_world_point_exact(
    world: Vec3,
    view_proj: Mat4,
    width: f32,
    height: f32,
) -> Option<[f32; 2]> {
    let clip = view_proj * world.extend(1.0);
    if clip.w <= 0.0 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    if !ndc.x.is_finite() || !ndc.y.is_finite() || ndc.z < -1.0 || ndc.z > 1.0 {
        return None;
    }
    Some([(ndc.x + 1.0) * 0.5 * width, (1.0 - ndc.y) * 0.5 * height])
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
