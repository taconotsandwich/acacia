use crate::{
    ObservationUnit, ObservationValue, QuadrantReadbackObservation, ResizeReadbackObservation,
    Rgba8ReadbackProjection,
};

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

pub(super) fn quadrant(
    observation: &QuadrantReadbackObservation,
) -> Vec<(&'static str, ObservationUnit, ObservationValue)> {
    let expected = quadrant_reference();
    let tight_pixels = active_pixels_match(
        &observation.tight,
        QUADRANT_WIDTH,
        QUADRANT_HEIGHT,
        &expected,
    );
    let padded_pixels = active_pixels_match(
        &observation.padded,
        QUADRANT_WIDTH,
        QUADRANT_HEIGHT,
        &expected,
    );
    let tight_row_bytes = active_row_bytes(QUADRANT_WIDTH);
    let tight_layout = exact_layout(
        &observation.tight,
        QUADRANT_WIDTH,
        QUADRANT_HEIGHT,
        tight_row_bytes,
    );
    let padded_layout = exact_layout(
        &observation.padded,
        QUADRANT_WIDTH,
        QUADRANT_HEIGHT,
        PADDED_ROW_BYTES,
    );
    let padding_changes =
        padding_change_count(&observation.padded, QUADRANT_WIDTH, QUADRANT_HEIGHT);
    let padding_exact = padded_layout && padding_changes == 0;
    vec![
        (
            "readback.width",
            ObservationUnit::Pixels,
            ObservationValue::U64(u64::from(observation.tight.width)),
        ),
        (
            "readback.height",
            ObservationUnit::Pixels,
            ObservationValue::U64(u64::from(observation.tight.height)),
        ),
        (
            "readback.row-layout",
            ObservationUnit::Unitless,
            ObservationValue::Text(if tight_layout && padded_layout {
                "tight rows and 256-byte-aligned padded rows".to_owned()
            } else {
                format!(
                    "tight={}x{}@{} bytes; padded={}x{}@{} bytes",
                    observation.tight.width,
                    observation.tight.height,
                    observation.tight.bytes_per_row,
                    observation.padded.width,
                    observation.padded.height,
                    observation.padded.bytes_per_row
                )
            }),
        ),
        (
            "readback.active-pixels",
            ObservationUnit::Unitless,
            ObservationValue::Text(if tight_pixels && padded_pixels {
                "every RGBA8 pixel equals the independent CPU quadrant reference".to_owned()
            } else {
                format!("tight-match={tight_pixels}; padded-match={padded_pixels}")
            }),
        ),
        (
            "tight.trailing-byte-count",
            ObservationUnit::Count,
            ObservationValue::U64(
                observation
                    .tight
                    .bytes
                    .len()
                    .saturating_sub(tight_row_bytes.saturating_mul(QUADRANT_HEIGHT as usize))
                    as u64,
            ),
        ),
        (
            "padded.padding-bytes",
            ObservationUnit::Unitless,
            ObservationValue::Text(if padding_exact {
                "every padding byte in each padded row retains the sentinel value".to_owned()
            } else {
                format!(
                    "layout-complete={padded_layout}; changed-padding-byte-count={padding_changes}"
                )
            }),
        ),
    ]
}

pub(super) fn resize(
    observation: &ResizeReadbackObservation,
) -> Vec<(&'static str, ObservationUnit, ObservationValue)> {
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
    let old_rows = extra_row_count(&observation.after_tight, RESIZE_AFTER_HEIGHT).max(
        extra_row_count(&observation.after_padded, RESIZE_AFTER_HEIGHT),
    );
    let red_pixels = active_color_count(
        &observation.after_tight,
        RESIZE_AFTER_WIDTH,
        RESIZE_AFTER_HEIGHT,
        RED,
    )
    .max(active_color_count(
        &observation.after_padded,
        RESIZE_AFTER_WIDTH,
        RESIZE_AFTER_HEIGHT,
        RED,
    ));
    let tight_expected_length =
        active_row_bytes(RESIZE_AFTER_WIDTH).saturating_mul(RESIZE_AFTER_HEIGHT as usize);
    let tight_tail = observation
        .after_tight
        .bytes
        .len()
        .saturating_sub(tight_expected_length);
    let padding_changes = padding_change_count(
        &observation.after_padded,
        RESIZE_AFTER_WIDTH,
        RESIZE_AFTER_HEIGHT,
    );
    vec![
        (
            "released-handle.state",
            ObservationUnit::Unitless,
            ObservationValue::Text(
                if observation.released_handle_invalid {
                    "invalid"
                } else {
                    "live"
                }
                .to_owned(),
            ),
        ),
        (
            "replacement-handle.identity",
            ObservationUnit::Unitless,
            ObservationValue::Text(
                if observation.replacement_handle_distinct {
                    "distinct from the released handle"
                } else {
                    "reused the released handle"
                }
                .to_owned(),
            ),
        ),
        (
            "replacement.width",
            ObservationUnit::Pixels,
            ObservationValue::U64(u64::from(observation.after_tight.width)),
        ),
        (
            "replacement.height",
            ObservationUnit::Pixels,
            ObservationValue::U64(u64::from(observation.after_tight.height)),
        ),
        (
            "replacement.active-pixels",
            ObservationUnit::Unitless,
            ObservationValue::Text(if all_pixels_exact {
                "exactly 7 by 2 blue RGBA8 pixels".to_owned()
            } else {
                format!(
                    "pre-red-tight={before_tight}; pre-red-padded={before_padded}; \
                     replacement-blue-tight={after_tight}; \
                     replacement-blue-padded={after_padded}"
                )
            }),
        ),
        (
            "replacement.old-row-count",
            ObservationUnit::Count,
            ObservationValue::U64(old_rows as u64),
        ),
        (
            "replacement.red-pixel-count",
            ObservationUnit::Count,
            ObservationValue::U64(red_pixels as u64),
        ),
        (
            "replacement.tight-tail-byte-count",
            ObservationUnit::Count,
            ObservationValue::U64(tight_tail as u64),
        ),
        (
            "replacement.padding-byte-change-count",
            ObservationUnit::Count,
            ObservationValue::U64(padding_changes as u64),
        ),
    ]
}

fn exact_tight_pixels(
    projection: &Rgba8ReadbackProjection,
    width: u32,
    height: u32,
    expected: &[u8],
) -> bool {
    exact_layout(projection, width, height, active_row_bytes(width))
        && active_pixels_match(projection, width, height, expected)
}

fn exact_padded_pixels(
    projection: &Rgba8ReadbackProjection,
    width: u32,
    height: u32,
    expected: &[u8],
) -> bool {
    exact_layout(projection, width, height, PADDED_ROW_BYTES)
        && active_pixels_match(projection, width, height, expected)
        && padding_change_count(projection, width, height) == 0
}

fn exact_layout(
    projection: &Rgba8ReadbackProjection,
    width: u32,
    height: u32,
    bytes_per_row: usize,
) -> bool {
    projection.width == width
        && projection.height == height
        && projection.bytes_per_row == bytes_per_row
        && projection.bytes.len() == bytes_per_row.saturating_mul(height as usize)
}

fn active_pixels_match(
    projection: &Rgba8ReadbackProjection,
    width: u32,
    height: u32,
    expected: &[u8],
) -> bool {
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
    declared.max(
        (projection.bytes.len() / projection.bytes_per_row)
            .saturating_sub(expected_height as usize),
    )
}

fn padding_change_count(projection: &Rgba8ReadbackProjection, width: u32, height: u32) -> usize {
    let active = active_row_bytes(width);
    if projection.bytes_per_row < active {
        return 0;
    }
    (0..height as usize)
        .filter_map(|row| {
            let start = row
                .checked_mul(projection.bytes_per_row)?
                .checked_add(active)?;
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
    let mut pixels =
        Vec::with_capacity(active_row_bytes(QUADRANT_WIDTH) * QUADRANT_HEIGHT as usize);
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
