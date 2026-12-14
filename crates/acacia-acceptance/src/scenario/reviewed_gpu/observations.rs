use super::ReviewedGpuAssertion;
use crate::{QuadrantReadbackObservation, ResizeReadbackObservation, Rgba8ReadbackProjection};

const BYTES_PER_PIXEL: usize = 4;
const PADDED_ROW_BYTES: usize = 256;
const PADDING_SENTINEL: u8 = 0xa5;

const QUADRANT_WIDTH: u32 = 8;
const QUADRANT_HEIGHT: u32 = 6;
const RESIZE_BEFORE_WIDTH: u32 = 4;
const RESIZE_BEFORE_HEIGHT: u32 = 3;
const RESIZE_AFTER_WIDTH: u32 = 7;
const RESIZE_AFTER_HEIGHT: u32 = 2;

const RED: [u8; BYTES_PER_PIXEL] = [255, 0, 0, 255];
const GREEN: [u8; BYTES_PER_PIXEL] = [0, 255, 0, 255];
const BLUE: [u8; BYTES_PER_PIXEL] = [0, 0, 255, 255];
const WHITE: [u8; BYTES_PER_PIXEL] = [255, 255, 255, 255];

#[derive(Debug, Eq, PartialEq)]
pub(super) struct QuadrantMetrics {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) row_layout: Result<(), String>,
    pub(super) active_pixels: Result<(), String>,
    pub(super) tight_trailing_bytes: usize,
    pub(super) padding_integrity: Result<(), String>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct ResizeMetrics {
    pub(super) released_handle_invalid: bool,
    pub(super) replacement_handle_distinct: bool,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) active_pixels: Result<(), String>,
    pub(super) old_rows: usize,
    pub(super) red_pixels: usize,
    pub(super) tight_tail: usize,
    pub(super) padding_changes: usize,
}

pub(super) fn verify_quadrant(
    observation: &QuadrantReadbackObservation,
    assertion: ReviewedGpuAssertion,
) -> Result<(), String> {
    let metrics = quadrant(observation);
    match assertion {
        ReviewedGpuAssertion::ReadbackLayout => {
            if metrics.width != QUADRANT_WIDTH || metrics.height != QUADRANT_HEIGHT {
                return Err(format!(
                    "expected {QUADRANT_WIDTH}x{QUADRANT_HEIGHT} readback, observed {}x{}",
                    metrics.width, metrics.height
                ));
            }
            metrics.row_layout
        }
        ReviewedGpuAssertion::ActivePixels => metrics.active_pixels,
        ReviewedGpuAssertion::PaddingIntegrity => {
            if metrics.tight_trailing_bytes != 0 {
                return Err(format!(
                    "tight readback had {} trailing bytes",
                    metrics.tight_trailing_bytes
                ));
            }
            metrics.padding_integrity
        }
        other => Err(format!("quadrant readback cannot verify {other:?}")),
    }
}

pub(super) fn verify_resize(
    observation: &ResizeReadbackObservation,
    assertion: ReviewedGpuAssertion,
) -> Result<(), String> {
    let metrics = resize(observation);
    match assertion {
        ReviewedGpuAssertion::ReplacementIdentity => {
            if !metrics.released_handle_invalid {
                return Err("released handle remained live".to_owned());
            }
            if !metrics.replacement_handle_distinct {
                return Err("replacement handle reused the released handle".to_owned());
            }
            Ok(())
        }
        ReviewedGpuAssertion::ReplacementPixels => {
            if metrics.width != RESIZE_AFTER_WIDTH || metrics.height != RESIZE_AFTER_HEIGHT {
                return Err(format!(
                    "expected {RESIZE_AFTER_WIDTH}x{RESIZE_AFTER_HEIGHT} replacement readback, \
                     observed {}x{}",
                    metrics.width, metrics.height
                ));
            }
            metrics.active_pixels
        }
        ReviewedGpuAssertion::NoStaleBytes => {
            if metrics.old_rows != 0
                || metrics.red_pixels != 0
                || metrics.tight_tail != 0
                || metrics.padding_changes != 0
            {
                return Err(format!(
                    "stale resize bytes found: old_rows={}; red_pixels={}; tight_tail={}; \
                     padding_changes={}",
                    metrics.old_rows, metrics.red_pixels, metrics.tight_tail, metrics.padding_changes
                ));
            }
            Ok(())
        }
        other => Err(format!("resize integrity cannot verify {other:?}")),
    }
}

pub(super) fn quadrant(observation: &QuadrantReadbackObservation) -> QuadrantMetrics {
    let expected = quadrant_reference();
    let tight_pixels = active_pixels_match(&observation.tight, QUADRANT_WIDTH, QUADRANT_HEIGHT, &expected);
    let padded_pixels = active_pixels_match(&observation.padded, QUADRANT_WIDTH, QUADRANT_HEIGHT, &expected);
    let tight_row_bytes = active_row_bytes(QUADRANT_WIDTH);
    let tight_layout = exact_layout(&observation.tight, QUADRANT_WIDTH, QUADRANT_HEIGHT, tight_row_bytes);
    let padded_layout = exact_layout(&observation.padded, QUADRANT_WIDTH, QUADRANT_HEIGHT, PADDED_ROW_BYTES);
    let padding_changes = padding_change_count(&observation.padded, QUADRANT_WIDTH, QUADRANT_HEIGHT);
    let padding_exact = padded_layout && padding_changes == 0;
    QuadrantMetrics {
        width: observation.tight.width,
        height: observation.tight.height,
        row_layout: if tight_layout && padded_layout {
            Ok(())
        } else {
            Err(format!(
                "tight={}x{}@{} bytes; padded={}x{}@{} bytes",
                observation.tight.width,
                observation.tight.height,
                observation.tight.bytes_per_row,
                observation.padded.width,
                observation.padded.height,
                observation.padded.bytes_per_row
            ))
        },
        active_pixels: if tight_pixels && padded_pixels {
            Ok(())
        } else {
            Err(format!("tight-match={tight_pixels}; padded-match={padded_pixels}"))
        },
        tight_trailing_bytes: observation
            .tight
            .bytes
            .len()
            .saturating_sub(tight_row_bytes.saturating_mul(QUADRANT_HEIGHT as usize)),
        padding_integrity: if padding_exact {
            Ok(())
        } else {
            Err(format!(
                "layout-complete={padded_layout}; changed-padding-byte-count={padding_changes}"
            ))
        },
    }
}

pub(super) fn resize(observation: &ResizeReadbackObservation) -> ResizeMetrics {
    let before = solid_reference(RESIZE_BEFORE_WIDTH, RESIZE_BEFORE_HEIGHT, RED);
    let after = solid_reference(RESIZE_AFTER_WIDTH, RESIZE_AFTER_HEIGHT, BLUE);
    let before_tight = exact_tight_pixels(
        &observation.before_tight,
        RESIZE_BEFORE_WIDTH,
        RESIZE_BEFORE_HEIGHT,
        &before,
    );
    let before_padded = exact_padded_pixels(
        &observation.before_padded,
        RESIZE_BEFORE_WIDTH,
        RESIZE_BEFORE_HEIGHT,
        &before,
    );
    let after_tight = exact_tight_pixels(
        &observation.after_tight,
        RESIZE_AFTER_WIDTH,
        RESIZE_AFTER_HEIGHT,
        &after,
    );
    let after_padded = exact_padded_pixels(
        &observation.after_padded,
        RESIZE_AFTER_WIDTH,
        RESIZE_AFTER_HEIGHT,
        &after,
    );
    let all_pixels_exact = before_tight && before_padded && after_tight && after_padded;
    let old_rows = extra_row_count(&observation.after_tight, RESIZE_AFTER_HEIGHT)
        .max(extra_row_count(&observation.after_padded, RESIZE_AFTER_HEIGHT));
    let red_pixels = active_color_count(&observation.after_tight, RESIZE_AFTER_WIDTH, RESIZE_AFTER_HEIGHT, RED).max(
        active_color_count(&observation.after_padded, RESIZE_AFTER_WIDTH, RESIZE_AFTER_HEIGHT, RED),
    );
    let tight_expected_length = active_row_bytes(RESIZE_AFTER_WIDTH).saturating_mul(RESIZE_AFTER_HEIGHT as usize);
    let tight_tail = observation
        .after_tight
        .bytes
        .len()
        .saturating_sub(tight_expected_length);
    let padding_changes = padding_change_count(&observation.after_padded, RESIZE_AFTER_WIDTH, RESIZE_AFTER_HEIGHT);
    ResizeMetrics {
        released_handle_invalid: observation.released_handle_invalid,
        replacement_handle_distinct: observation.replacement_handle_distinct,
        width: observation.after_tight.width,
        height: observation.after_tight.height,
        active_pixels: if all_pixels_exact {
            Ok(())
        } else {
            Err(format!(
                "pre-red-tight={before_tight}; pre-red-padded={before_padded}; \
                 replacement-blue-tight={after_tight}; \
                 replacement-blue-padded={after_padded}"
            ))
        },
        old_rows,
        red_pixels,
        tight_tail,
        padding_changes,
    }
}

fn exact_tight_pixels(projection: &Rgba8ReadbackProjection, width: u32, height: u32, expected: &[u8]) -> bool {
    exact_layout(projection, width, height, active_row_bytes(width))
        && active_pixels_match(projection, width, height, expected)
}

fn exact_padded_pixels(projection: &Rgba8ReadbackProjection, width: u32, height: u32, expected: &[u8]) -> bool {
    exact_layout(projection, width, height, PADDED_ROW_BYTES)
        && active_pixels_match(projection, width, height, expected)
        && padding_change_count(projection, width, height) == 0
}

fn exact_layout(projection: &Rgba8ReadbackProjection, width: u32, height: u32, bytes_per_row: usize) -> bool {
    projection.width == width
        && projection.height == height
        && projection.bytes_per_row == bytes_per_row
        && projection.bytes.len() == bytes_per_row.saturating_mul(height as usize)
}

fn active_pixels_match(projection: &Rgba8ReadbackProjection, width: u32, height: u32, expected: &[u8]) -> bool {
    let row_bytes = active_row_bytes(width);
    if projection.width != width
        || projection.height != height
        || projection.bytes_per_row < row_bytes
        || expected.len() != row_bytes.saturating_mul(height as usize)
    {
        return false;
    }
    (0..height as usize).all(|row| {
        let actual_start = row.saturating_mul(projection.bytes_per_row);
        let expected_start = row.saturating_mul(row_bytes);
        projection
            .bytes
            .get(actual_start..actual_start.saturating_add(row_bytes))
            == expected.get(expected_start..expected_start.saturating_add(row_bytes))
    })
}

fn active_color_count(
    projection: &Rgba8ReadbackProjection,
    width: u32,
    height: u32,
    color: [u8; BYTES_PER_PIXEL],
) -> usize {
    let row_bytes = active_row_bytes(width);
    if projection.bytes_per_row < row_bytes {
        return 0;
    }
    (0..height as usize)
        .filter_map(|row| {
            let start = row.checked_mul(projection.bytes_per_row)?;
            projection.bytes.get(start..start.checked_add(row_bytes)?)
        })
        .flat_map(|row| row.as_chunks::<BYTES_PER_PIXEL>().0)
        .filter(|pixel| **pixel == color)
        .count()
}

fn extra_row_count(projection: &Rgba8ReadbackProjection, expected_height: u32) -> usize {
    let declared = projection.height.saturating_sub(expected_height) as usize;
    if projection.bytes_per_row == 0 {
        return declared;
    }
    declared.max((projection.bytes.len() / projection.bytes_per_row).saturating_sub(expected_height as usize))
}

fn padding_change_count(projection: &Rgba8ReadbackProjection, width: u32, height: u32) -> usize {
    let active = active_row_bytes(width);
    if projection.bytes_per_row < active {
        return 0;
    }
    (0..height as usize)
        .filter_map(|row| {
            let start = row.checked_mul(projection.bytes_per_row)?.checked_add(active)?;
            let end = (row + 1).checked_mul(projection.bytes_per_row)?;
            projection.bytes.get(start..end)
        })
        .flat_map(<[u8]>::iter)
        .filter(|byte| **byte != PADDING_SENTINEL)
        .count()
}

fn active_row_bytes(width: u32) -> usize {
    width as usize * BYTES_PER_PIXEL
}

fn quadrant_reference() -> Vec<u8> {
    let mut pixels = Vec::with_capacity(active_row_bytes(QUADRANT_WIDTH) * QUADRANT_HEIGHT as usize);
    for y in 0..QUADRANT_HEIGHT {
        for x in 0..QUADRANT_WIDTH {
            let color = match (x < QUADRANT_WIDTH / 2, y < QUADRANT_HEIGHT / 2) {
                (true, true) => RED,
                (false, true) => GREEN,
                (true, false) => BLUE,
                (false, false) => WHITE,
            };
            pixels.extend_from_slice(&color);
        }
    }
    pixels
}

fn solid_reference(width: u32, height: u32, color: [u8; BYTES_PER_PIXEL]) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(active_row_bytes(width) * height as usize);
    for _ in 0..width as usize * height as usize {
        pixels.extend_from_slice(&color);
    }
    pixels
}

#[cfg(test)]
#[path = "../../tests/scenario/reviewed_gpu/observations/mod.rs"]
mod tests;
