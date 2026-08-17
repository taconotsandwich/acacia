pub(in super::super) fn draw_line(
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

#[cfg(feature = "editor-package-acacia-rendering2d")]
pub(in super::super) fn draw_cross(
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

#[cfg(feature = "editor-package-acacia-ui")]
pub(in super::super) fn draw_screen_rect(
    frame: &mut [u8],
    width: u32,
    height: u32,
    rect: [u32; 4],
    color: [u8; 4],
) {
    let [x, y, w, h] = rect;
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

pub(in super::super) fn restore_rgba_rect(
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

pub(in super::super) fn clear_rgba_rect(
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

#[cfg(feature = "editor-package-acacia-rendering2d")]
pub(in super::super) fn draw_polyline(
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
pub(in super::super) fn draw_projected_polyline(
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

pub(in super::super) fn blend_pixel(frame: &mut [u8], width: u32, x: u32, y: u32, color: [u8; 4]) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparent_targets_receive_premultiplied_source_over_pixels() {
        let mut frame = [0; 4];

        blend_pixel(&mut frame, 1, 0, 0, [200, 100, 50, 128]);

        assert_eq!(frame, [100, 50, 25, 128]);
    }

    #[test]
    fn clear_rect_only_removes_the_requested_pixels() {
        let mut frame = [255; 4 * 4 * 4];

        clear_rgba_rect(&mut frame, 4, 4, [1, 1, 2, 2]);

        for y in 0..4 {
            for x in 0..4 {
                let pixel = &frame[((y * 4 + x) * 4)..((y * 4 + x + 1) * 4)];
                let cleared = (1..3).contains(&x) && (1..3).contains(&y);
                assert_eq!(pixel, if cleared { &[0; 4] } else { &[255; 4] });
            }
        }
    }
}
