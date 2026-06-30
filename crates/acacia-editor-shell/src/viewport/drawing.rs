use glam::{Mat4, Vec2, Vec3};

#[cfg(feature = "editor-package-acacia-render2d")]
const EDITOR_2D_GRID_TARGET_PX: f32 = 48.0;
#[cfg(feature = "editor-package-acacia-render2d")]
const EDITOR_2D_GRID_MAX_LINES: i32 = 4096;
#[cfg(feature = "editor-package-acacia-render2d")]
const EDITOR_2D_GRID_MINOR: [u8; 4] = [210, 216, 226, 54];
#[cfg(feature = "editor-package-acacia-render2d")]
const EDITOR_2D_GRID_MAJOR: [u8; 4] = [232, 236, 244, 86];
#[cfg(feature = "editor-package-acacia-render2d")]
const EDITOR_2D_GRID_AXIS_X: [u8; 4] = [232, 96, 96, 150];
#[cfg(feature = "editor-package-acacia-render2d")]
const EDITOR_2D_GRID_AXIS_Y: [u8; 4] = [96, 220, 132, 150];
#[cfg(feature = "editor-package-acacia-render2d")]
pub(super) fn draw_editor_2d_grid(
    frame: &mut [u8],
    width: u32,
    height: u32,
    rect: acacia_render2d::Rect2,
) {
    if width == 0 || height == 0 || rect.width() <= f32::EPSILON || rect.height() <= f32::EPSILON {
        return;
    }
    let expected_len = width as usize * height as usize * 4;
    if frame.len() < expected_len {
        return;
    }

    let world_per_pixel = rect.height() / height as f32;
    let step = nice_grid_step(world_per_pixel * EDITOR_2D_GRID_TARGET_PX);
    if step <= f32::EPSILON {
        return;
    }

    let start_x = (rect.min.x / step).floor() as i32;
    let end_x = (rect.max.x / step).ceil() as i32;
    let start_y = (rect.min.y / step).floor() as i32;
    let end_y = (rect.max.y / step).ceil() as i32;
    if end_x - start_x > EDITOR_2D_GRID_MAX_LINES || end_y - start_y > EDITOR_2D_GRID_MAX_LINES {
        return;
    }

    for line in start_x..=end_x {
        let world_x = line as f32 * step;
        let x = ((world_x - rect.min.x) / rect.width() * width as f32).round() as i32;
        let color = if line == 0 {
            EDITOR_2D_GRID_AXIS_Y
        } else if line.rem_euclid(10) == 0 {
            EDITOR_2D_GRID_MAJOR
        } else {
            EDITOR_2D_GRID_MINOR
        };
        draw_vertical_line(frame, width, height, x, color);
    }

    for line in start_y..=end_y {
        let world_y = line as f32 * step;
        let y = ((rect.max.y - world_y) / rect.height() * height as f32).round() as i32;
        let color = if line == 0 {
            EDITOR_2D_GRID_AXIS_X
        } else if line.rem_euclid(10) == 0 {
            EDITOR_2D_GRID_MAJOR
        } else {
            EDITOR_2D_GRID_MINOR
        };
        draw_horizontal_line(frame, width, height, y, color);
    }
}

#[cfg(feature = "editor-package-acacia-render2d")]
fn nice_grid_step(target: f32) -> f32 {
    if !target.is_finite() || target <= f32::EPSILON {
        return 1.0;
    }
    let exponent = target.log10().floor();
    let base = 10.0_f32.powf(exponent);
    let normalized = target / base;
    let multiplier = if normalized <= 1.0 {
        1.0
    } else if normalized <= 2.0 {
        2.0
    } else if normalized <= 5.0 {
        5.0
    } else {
        10.0
    };
    multiplier * base
}

#[cfg(feature = "editor-package-acacia-render2d")]
fn draw_vertical_line(frame: &mut [u8], width: u32, height: u32, x: i32, color: [u8; 4]) {
    if x < 0 || x >= width as i32 {
        return;
    }
    let x = x as u32;
    for y in 0..height {
        blend_pixel(frame, width, x, y, color);
    }
}

#[cfg(feature = "editor-package-acacia-render2d")]
fn draw_horizontal_line(frame: &mut [u8], width: u32, height: u32, y: i32, color: [u8; 4]) {
    if y < 0 || y >= height as i32 {
        return;
    }
    let y = y as u32;
    for x in 0..width {
        blend_pixel(frame, width, x, y, color);
    }
}

pub(super) fn draw_line(
    frame: &mut [u8],
    width: u32,
    height: u32,
    a: (i32, i32),
    b: (i32, i32),
    color: [u8; 4],
) {
    let (mut x0, mut y0) = a;
    let (x1, y1) = b;
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        if x0 >= 0 && y0 >= 0 && x0 < width as i32 && y0 < height as i32 {
            blend_pixel(frame, width, x0 as u32, y0 as u32, color);
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

#[cfg(feature = "editor-package-acacia-render2d")]
pub(super) fn draw_cross(
    frame: &mut [u8],
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    radius: i32,
    color: [u8; 4],
) {
    draw_line(
        frame,
        width,
        height,
        (x - radius, y),
        (x + radius, y),
        color,
    );
    draw_line(
        frame,
        width,
        height,
        (x, y - radius),
        (x, y + radius),
        color,
    );
}

#[cfg(feature = "editor-package-acacia-render2d")]
pub(super) fn world_point_to_screen_2d(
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

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn draw_screen_rect(
    frame: &mut [u8],
    width: u32,
    height: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    color: [u8; 4],
) {
    if width == 0 || height == 0 || w == 0 || h == 0 {
        return;
    }
    let x0 = x.min(width - 1);
    let y0 = y.min(height - 1);
    let x1 = x.saturating_add(w).min(width - 1);
    let y1 = y.saturating_add(h).min(height - 1);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    draw_line(
        frame,
        width,
        height,
        (x0 as i32, y0 as i32),
        (x1 as i32, y0 as i32),
        color,
    );
    draw_line(
        frame,
        width,
        height,
        (x1 as i32, y0 as i32),
        (x1 as i32, y1 as i32),
        color,
    );
    draw_line(
        frame,
        width,
        height,
        (x1 as i32, y1 as i32),
        (x0 as i32, y1 as i32),
        color,
    );
    draw_line(
        frame,
        width,
        height,
        (x0 as i32, y1 as i32),
        (x0 as i32, y0 as i32),
        color,
    );
}

#[cfg(all(
    feature = "editor-package-acacia-render2d",
    feature = "editor-package-acacia-ui"
))]
pub(super) fn screen_rect_from_world_rect(
    view_rect: acacia_render2d::Rect2,
    rect: acacia_render2d::Rect2,
    width: u32,
    height: u32,
) -> Option<[u32; 4]> {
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
    let left = x0.min(x1).floor().clamp(0.0, width_f);
    let right = x0.max(x1).ceil().clamp(0.0, width_f);
    let top = y0.min(y1).floor().clamp(0.0, height_f);
    let bottom = y0.max(y1).ceil().clamp(0.0, height_f);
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

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn scale_screen_rect(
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

pub(super) fn restore_rgba_rect(
    source: &[u8],
    target: &mut [u8],
    width: u32,
    height: u32,
    rect: [u32; 4],
) {
    let [x, y, w, h] = rect;
    let x0 = x.min(width);
    let y0 = y.min(height);
    let x1 = x.saturating_add(w).min(width);
    let y1 = y.saturating_add(h).min(height);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let stride = width as usize * 4;
    for row in y0 as usize..y1 as usize {
        let start = row.saturating_mul(stride).saturating_add(x0 as usize * 4);
        let end = row.saturating_mul(stride).saturating_add(x1 as usize * 4);
        if end <= source.len() && end <= target.len() {
            target[start..end].copy_from_slice(&source[start..end]);
        }
    }
}

#[cfg(feature = "editor-package-acacia-render2d")]
pub(super) fn draw_polyline(
    frame: &mut [u8],
    width: u32,
    height: u32,
    points: &[(i32, i32); 4],
    color: [u8; 4],
) {
    for index in 0..points.len() {
        draw_line(
            frame,
            width,
            height,
            points[index],
            points[(index + 1) % points.len()],
            color,
        );
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn draw_projected_polyline(
    frame: &mut [u8],
    width: u32,
    height: u32,
    points: &[Option<(i32, i32)>; 4],
    color: [u8; 4],
) {
    for index in 0..points.len() {
        if let (Some(a), Some(b)) = (points[index], points[(index + 1) % points.len()]) {
            draw_line(frame, width, height, a, b, color);
        }
    }
}

pub(super) fn project_world_point(
    world: Vec3,
    view_proj: Mat4,
    width: f32,
    height: f32,
) -> Option<(i32, i32)> {
    let clip = view_proj * world.extend(1.0);
    if clip.w <= 0.0 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    if !ndc.x.is_finite() || !ndc.y.is_finite() || ndc.z < -1.0 || ndc.z > 1.0 {
        return None;
    }
    let x = ((ndc.x + 1.0) * 0.5 * width).round() as i32;
    let y = ((1.0 - ndc.y) * 0.5 * height).round() as i32;
    Some((x, y))
}

fn blend_pixel(frame: &mut [u8], width: u32, x: u32, y: u32, color: [u8; 4]) {
    let idx = ((y * width + x) * 4) as usize;
    if idx + 3 >= frame.len() {
        return;
    }
    let alpha = color[3] as f32 / 255.0;
    let inv_alpha = 1.0 - alpha;
    frame[idx] = (color[0] as f32 * alpha + frame[idx] as f32 * inv_alpha).round() as u8;
    frame[idx + 1] = (color[1] as f32 * alpha + frame[idx + 1] as f32 * inv_alpha).round() as u8;
    frame[idx + 2] = (color[2] as f32 * alpha + frame[idx + 2] as f32 * inv_alpha).round() as u8;
    frame[idx + 3] = frame[idx + 3].max(color[3]);
}
