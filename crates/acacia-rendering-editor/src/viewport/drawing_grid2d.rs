macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_core::Rect;
use acacia_editor_theme::TEXT;
use acacia_editor_theme::viewport::{
    AXIS_X, AXIS_Y, GRID_2D_MAJOR_ALPHA, GRID_2D_SPACING_PX, GRID_AXIS_ALPHA, GRID_MINOR_ALPHA, rgba_u8, with_alpha,
};
use super::pixels::blend_pixel;

const EDITOR_2D_GRID_MAX_LINES: i32 = 4096;
const PIXEL_GRID_MIN_SPACING_PX: f32 = 6.0;

/// Draw the 2D view's grid of `rect` over `frame`. When `pixels_per_unit` is
/// given and one art pixel spans at least `PIXEL_GRID_MIN_SPACING_PX` logical
/// pixels within the line cap, minor lines mark `1 / PPU` art pixels and major
/// lines mark whole world units; otherwise lines fall back to a 1, 2, 5 ladder
/// spaced about `GRID_2D_SPACING_PX` logical pixels apart.
#[doc(hidden)]
$test_visibility fn draw_editor_2d_grid(
    frame: &mut [u8],
    width: u32,
    height: u32,
    rect: Rect,
    scale_factor: f32,
    pixels_per_unit: Option<f32>,
) {
    if width == 0 || height == 0 || rect.width() <= f32::EPSILON || rect.height() <= f32::EPSILON {
        return;
    }
    let expected_len = width as usize * height as usize * 4;
    if frame.len() < expected_len {
        return;
    }

    let minor = rgba_u8(with_alpha(TEXT, GRID_MINOR_ALPHA));
    let major = rgba_u8(with_alpha(TEXT, GRID_2D_MAJOR_ALPHA));
    let axis_x = rgba_u8(with_alpha(AXIS_X, GRID_AXIS_ALPHA));
    let axis_y = rgba_u8(with_alpha(AXIS_Y, GRID_AXIS_ALPHA));

    if let Some(ppu) = pixels_per_unit
        && ppu.is_finite()
        && ppu > f32::EPSILON
        && (height as f32 / rect.height()) / ppu >= PIXEL_GRID_MIN_SPACING_PX * scale_factor
        && draw_pixel_grid(frame, width, height, rect, ppu, minor, major, axis_x, axis_y)
    {
        return;
    }

    let world_per_pixel = rect.height() / height as f32;
    let step = nice_grid_step(world_per_pixel * GRID_2D_SPACING_PX * scale_factor);
    if step <= f32::EPSILON {
        return;
    }

    let start_x = (rect.min().x / step).floor() as i32;
    let end_x = (rect.max().x / step).ceil() as i32;
    let start_y = (rect.min().y / step).floor() as i32;
    let end_y = (rect.max().y / step).ceil() as i32;
    if end_x - start_x > EDITOR_2D_GRID_MAX_LINES || end_y - start_y > EDITOR_2D_GRID_MAX_LINES {
        return;
    }

    for line in start_x..=end_x {
        let world_x = line as f32 * step;
        let x = ((world_x - rect.min().x) / rect.width() * width as f32).round() as i32;
        let color = if line == 0 {
            axis_y
        } else if line.rem_euclid(10) == 0 {
            major
        } else {
            minor
        };
        draw_vertical_line(frame, width, height, x, color);
    }

    for line in start_y..=end_y {
        let world_y = line as f32 * step;
        let y = ((rect.max().y - world_y) / rect.height() * height as f32).round() as i32;
        let color = if line == 0 {
            axis_x
        } else if line.rem_euclid(10) == 0 {
            major
        } else {
            minor
        };
        draw_horizontal_line(frame, width, height, y, color);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_pixel_grid(
    frame: &mut [u8],
    width: u32,
    height: u32,
    rect: Rect,
    ppu: f32,
    minor: [u8; 4],
    major: [u8; 4],
    axis_x: [u8; 4],
    axis_y: [u8; 4],
) -> bool {
    let start_x_f = (f64::from(rect.min().x) * f64::from(ppu)).floor();
    let end_x_f = (f64::from(rect.max().x) * f64::from(ppu)).ceil();
    let start_y_f = (f64::from(rect.min().y) * f64::from(ppu)).floor();
    let end_y_f = (f64::from(rect.max().y) * f64::from(ppu)).ceil();
    let max_lines = f64::from(EDITOR_2D_GRID_MAX_LINES);
    if end_x_f - start_x_f > max_lines
        || end_y_f - start_y_f > max_lines
        || start_x_f < f64::from(i32::MIN)
        || end_x_f > f64::from(i32::MAX)
        || start_y_f < f64::from(i32::MIN)
        || end_y_f > f64::from(i32::MAX)
    {
        return false;
    }
    let (start_x, end_x) = (start_x_f as i32, end_x_f as i32);
    let (start_y, end_y) = (start_y_f as i32, end_y_f as i32);

    for line in start_x..=end_x {
        let world_x = line as f32 / ppu;
        let x = ((world_x - rect.min().x) / rect.width() * width as f32).round() as i32;
        let color = if line == 0 {
            axis_y
        } else if is_world_unit_line(line, ppu) {
            major
        } else {
            minor
        };
        draw_vertical_line(frame, width, height, x, color);
    }

    for line in start_y..=end_y {
        let world_y = line as f32 / ppu;
        let y = ((rect.max().y - world_y) / rect.height() * height as f32).round() as i32;
        let color = if line == 0 {
            axis_x
        } else if is_world_unit_line(line, ppu) {
            major
        } else {
            minor
        };
        draw_horizontal_line(frame, width, height, y, color);
    }
    true
}

fn is_world_unit_line(line: i32, ppu: f32) -> bool {
    let rounded = ppu.round();
    if (ppu - rounded).abs() <= 1e-4 && rounded >= 1.0 && rounded <= i32::MAX as f32 {
        line.rem_euclid(rounded as i32) == 0
    } else {
        let world = line as f32 / ppu;
        (world - world.round()).abs() <= 1e-4
    }
}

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

fn draw_vertical_line(frame: &mut [u8], width: u32, height: u32, x: i32, color: [u8; 4]) {
    if x < 0 || x >= width as i32 {
        return;
    }
    let x = x as u32;
    for y in 0..height {
        blend_pixel(frame, width, x, y, color);
    }
}

fn draw_horizontal_line(frame: &mut [u8], width: u32, height: u32, y: i32, color: [u8; 4]) {
    if y < 0 || y >= height as i32 {
        return;
    }
    let y = y as u32;
    for x in 0..width {
        blend_pixel(frame, width, x, y, color);
    }
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
