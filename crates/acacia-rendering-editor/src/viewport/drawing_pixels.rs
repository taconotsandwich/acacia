#[cfg(test)]
#[path = "../tests/viewport/drawing_pixels/mod.rs"]
mod tests;

macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
/// Paint the line from `a` to `b` over `frame`, `thickness` pixels thick
/// (at least one): parallel one-pixel lines side by side across its minor
/// axis, so no pixel is blended twice.
#[doc(hidden)]
$test_visibility fn draw_line(
    frame: &mut [u8],
    width: u32,
    height: u32,
    a: (i32, i32),
    b: (i32, i32),
    color: [u8; 4],
    thickness: u32,
) {
    let thickness = thickness.clamp(1, i32::MAX as u32) as i32;
    let mostly_horizontal = (b.0 - a.0).abs() >= (b.1 - a.1).abs();
    let first = -(thickness - 1) / 2;
    for offset in first..first + thickness {
        let (dx, dy) = if mostly_horizontal { (0, offset) } else { (offset, 0) };
        draw_thin_line(frame, width, height, (a.0 + dx, a.1 + dy), (b.0 + dx, b.1 + dy), color);
    }
}

fn draw_thin_line(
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

/// Fill the triangle `points`, in screen pixels of either winding, over
/// `frame`. A pixel is filled when its centre is inside; a centre on an edge
/// only for a top or left edge, so triangles sharing an edge fill each pixel
/// along it once.
#[doc(hidden)]
$test_visibility fn fill_triangle(
    frame: &mut [u8],
    width: u32,
    height: u32,
    points: [[f32; 2]; 3],
    color: [u8; 4],
) {
    let [mut a, mut b, c] = points;
    let area = edge(a, b, c);
    if !area.is_finite() || area == 0.0 {
        return;
    }
    if area < 0.0 {
        std::mem::swap(&mut a, &mut b);
    }
    let x0 = a[0].min(b[0]).min(c[0]).floor().max(0.0);
    let y0 = a[1].min(b[1]).min(c[1]).floor().max(0.0);
    let x1 = a[0].max(b[0]).max(c[0]).ceil().min(width as f32);
    let y1 = a[1].max(b[1]).max(c[1]).ceil().min(height as f32);
    for y in y0 as u32..y1.max(0.0) as u32 {
        for x in x0 as u32..x1.max(0.0) as u32 {
            let centre = [x as f32 + 0.5, y as f32 + 0.5];
            if covers(b, c, centre) && covers(c, a, centre) && covers(a, b, centre) {
                blend_pixel(frame, width, x, y, color);
            }
        }
    }
}

/// Twice the signed area of `(from, to, point)`: positive when `point` is on
/// the inner side of a positively wound triangle's edge `from`-`to`.
fn edge(from: [f32; 2], to: [f32; 2], point: [f32; 2]) -> f32 {
    (to[0] - from[0]) * (point[1] - from[1]) - (to[1] - from[1]) * (point[0] - from[0])
}

fn covers(from: [f32; 2], to: [f32; 2], point: [f32; 2]) -> bool {
    let side = edge(from, to, point);
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    side > 0.0 || (side == 0.0 && (dy < 0.0 || (dy == 0.0 && dx > 0.0)))
}

#[doc(hidden)]
$test_visibility fn restore_rgba_rect(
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

#[doc(hidden)]
$test_visibility fn clear_rgba_rect(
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
        if end <= target.len() {
            target[start..end].fill(0);
        }
    }
}

#[doc(hidden)]
$test_visibility fn blend_pixel(frame: &mut [u8], width: u32, x: u32, y: u32, color: [u8; 4]) {
    let idx = ((y * width + x) * 4) as usize;
    if idx + 3 >= frame.len() {
        return;
    }
    let alpha = color[3] as f32 / 255.0;
    let inv_alpha = 1.0 - alpha;
    let destination_alpha = frame[idx + 3] as f32 / 255.0;
    frame[idx] = (color[0] as f32 * alpha + frame[idx] as f32 * inv_alpha).round() as u8;
    frame[idx + 1] = (color[1] as f32 * alpha + frame[idx + 1] as f32 * inv_alpha).round() as u8;
    frame[idx + 2] = (color[2] as f32 * alpha + frame[idx + 2] as f32 * inv_alpha).round() as u8;
    frame[idx + 3] = ((alpha + destination_alpha * inv_alpha) * 255.0).round() as u8;
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
