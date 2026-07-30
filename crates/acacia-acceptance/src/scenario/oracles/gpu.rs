use std::fmt;

use serde::{Deserialize, Serialize};

const RGBA8_BYTES_PER_PIXEL: usize = 4;
const QUADRANT_WIDTH: u32 = 8;
const QUADRANT_HEIGHT: u32 = 6;
const RESIZE_BEFORE_WIDTH: u32 = 4;
const RESIZE_BEFORE_HEIGHT: u32 = 3;
const RESIZE_AFTER_WIDTH: u32 = 7;
const RESIZE_AFTER_HEIGHT: u32 = 2;
const PADDED_ROW_BYTES: usize = 256;
const PADDING_SENTINEL: u8 = 0xa5;

const RED: [u8; RGBA8_BYTES_PER_PIXEL] = [255, 0, 0, 255];
const GREEN: [u8; RGBA8_BYTES_PER_PIXEL] = [0, 255, 0, 255];
const BLUE: [u8; RGBA8_BYTES_PER_PIXEL] = [0, 0, 255, 255];
const WHITE: [u8; RGBA8_BYTES_PER_PIXEL] = [255, 255, 255, 255];

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rgba8ReadbackProjection {
    pub width: u32,
    pub height: u32,
    pub bytes_per_row: usize,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct QuadrantReadbackObservation {
    pub tight: Rgba8ReadbackProjection,
    pub padded: Rgba8ReadbackProjection,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResizeReadbackObservation {
    pub released_handle_invalid: bool,
    pub replacement_handle_distinct: bool,
    pub before_tight: Rgba8ReadbackProjection,
    pub before_padded: Rgba8ReadbackProjection,
    pub after_tight: Rgba8ReadbackProjection,
    pub after_padded: Rgba8ReadbackProjection,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GpuReadbackOracleError {
    violations: Vec<String>,
}

impl GpuReadbackOracleError {
    #[must_use]
    pub fn violations(&self) -> &[String] {
        &self.violations
    }
}

impl fmt::Display for GpuReadbackOracleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.violations.join("; "))
    }
}

impl std::error::Error for GpuReadbackOracleError {}

pub fn qualify_quadrant_readback(
    observation: &QuadrantReadbackObservation,
) -> Result<(), GpuReadbackOracleError> {
    let expected = quadrant_pixels();
    let mut violations = Vec::new();
    qualify_tight_readback(
        &mut violations,
        "quadrant tight readback",
        &observation.tight,
        QUADRANT_WIDTH,
        QUADRANT_HEIGHT,
        &expected,
    );
    qualify_padded_readback(
        &mut violations,
        "quadrant padded readback",
        &observation.padded,
        QUADRANT_WIDTH,
        QUADRANT_HEIGHT,
        &expected,
    );
    finish(violations)
}

pub fn qualify_resize_readback(
    observation: &ResizeReadbackObservation,
) -> Result<(), GpuReadbackOracleError> {
    let before = solid_pixels(RESIZE_BEFORE_WIDTH, RESIZE_BEFORE_HEIGHT, RED);
    let after = solid_pixels(RESIZE_AFTER_WIDTH, RESIZE_AFTER_HEIGHT, BLUE);
    let mut violations = Vec::new();
    if !observation.released_handle_invalid {
        violations.push("released texture handle remained live after replacement".to_owned());
    }
    if !observation.replacement_handle_distinct {
        violations.push("replacement texture reused the released handle identity".to_owned());
    }
    qualify_tight_readback(
        &mut violations,
        "pre-resize tight readback",
        &observation.before_tight,
        RESIZE_BEFORE_WIDTH,
        RESIZE_BEFORE_HEIGHT,
        &before,
    );
    qualify_padded_readback(
        &mut violations,
        "pre-resize padded readback",
        &observation.before_padded,
        RESIZE_BEFORE_WIDTH,
        RESIZE_BEFORE_HEIGHT,
        &before,
    );
    qualify_tight_readback(
        &mut violations,
        "post-resize tight readback",
        &observation.after_tight,
        RESIZE_AFTER_WIDTH,
        RESIZE_AFTER_HEIGHT,
        &after,
    );
    qualify_padded_readback(
        &mut violations,
        "post-resize padded readback",
        &observation.after_padded,
        RESIZE_AFTER_WIDTH,
        RESIZE_AFTER_HEIGHT,
        &after,
    );
    finish(violations)
}

fn qualify_tight_readback(
    violations: &mut Vec<String>,
    label: &str,
    actual: &Rgba8ReadbackProjection,
    expected_width: u32,
    expected_height: u32,
    expected_pixels: &[u8],
) {
    qualify_dimensions(violations, label, actual, expected_width, expected_height);
    let Some(expected_row_bytes) = active_row_bytes(expected_width) else {
        violations.push(format!("{label} expected row byte count overflowed"));
        return;
    };
    require_equal(
        violations,
        &format!("{label} row byte count"),
        actual.bytes_per_row,
        expected_row_bytes,
    );
    require_equal(
        violations,
        &format!("{label} total byte count"),
        actual.bytes.len(),
        expected_pixels.len(),
    );
    compare_active_pixels(
        violations,
        label,
        actual,
        expected_width,
        expected_height,
        expected_pixels,
    );
}

fn qualify_padded_readback(
    violations: &mut Vec<String>,
    label: &str,
    actual: &Rgba8ReadbackProjection,
    expected_width: u32,
    expected_height: u32,
    expected_pixels: &[u8],
) {
    qualify_dimensions(violations, label, actual, expected_width, expected_height);
    let Some(expected_row_bytes) = active_row_bytes(expected_width) else {
        violations.push(format!("{label} expected row byte count overflowed"));
        return;
    };
    require_equal(
        violations,
        &format!("{label} padded row byte count"),
        actual.bytes_per_row,
        PADDED_ROW_BYTES,
    );
    if actual.bytes_per_row < expected_row_bytes {
        violations.push(format!(
            "{label} row pitch is too short: expected at least {expected_row_bytes}, observed {}",
            actual.bytes_per_row
        ));
    }
    let expected_total = PADDED_ROW_BYTES.checked_mul(expected_height as usize);
    match expected_total {
        Some(expected_total) => require_equal(
            violations,
            &format!("{label} total byte count"),
            actual.bytes.len(),
            expected_total,
        ),
        None => violations.push(format!("{label} expected total byte count overflowed")),
    }
    compare_active_pixels(
        violations,
        label,
        actual,
        expected_width,
        expected_height,
        expected_pixels,
    );
    qualify_padding(
        violations,
        label,
        actual,
        expected_row_bytes,
        expected_height,
        PADDING_SENTINEL,
    );
}

fn qualify_dimensions(
    violations: &mut Vec<String>,
    label: &str,
    actual: &Rgba8ReadbackProjection,
    expected_width: u32,
    expected_height: u32,
) {
    require_equal(
        violations,
        &format!("{label} width"),
        actual.width,
        expected_width,
    );
    require_equal(
        violations,
        &format!("{label} height"),
        actual.height,
        expected_height,
    );
}

fn compare_active_pixels(
    violations: &mut Vec<String>,
    label: &str,
    actual: &Rgba8ReadbackProjection,
    expected_width: u32,
    expected_height: u32,
    expected_pixels: &[u8],
) {
    let Some(active_row_bytes) = active_row_bytes(expected_width) else {
        return;
    };
    if actual.bytes_per_row < active_row_bytes {
        return;
    }
    for row in 0..expected_height as usize {
        let Some(actual_start) = row.checked_mul(actual.bytes_per_row) else {
            violations.push(format!("{label} row {row} offset overflowed"));
            return;
        };
        let Some(actual_end) = actual_start.checked_add(active_row_bytes) else {
            violations.push(format!("{label} row {row} active range overflowed"));
            return;
        };
        let expected_start = row * active_row_bytes;
        let expected_end = expected_start + active_row_bytes;
        let Some(actual_row) = actual.bytes.get(actual_start..actual_end) else {
            violations.push(format!(
                "{label} row {row} is truncated before byte {actual_end}"
            ));
            continue;
        };
        let expected_row = &expected_pixels[expected_start..expected_end];
        if actual_row != expected_row {
            let first_difference = actual_row
                .iter()
                .zip(expected_row)
                .position(|(actual, expected)| actual != expected)
                .unwrap_or(0);
            let x = first_difference / RGBA8_BYTES_PER_PIXEL;
            let channel = first_difference % RGBA8_BYTES_PER_PIXEL;
            violations.push(format!(
                "{label} pixel differs at ({x}, {row}) channel {channel}: expected {}, observed {}",
                expected_row[first_difference], actual_row[first_difference]
            ));
        }
    }
}

fn qualify_padding(
    violations: &mut Vec<String>,
    label: &str,
    actual: &Rgba8ReadbackProjection,
    active_row_bytes: usize,
    expected_height: u32,
    padding_sentinel: u8,
) {
    if actual.bytes_per_row < active_row_bytes {
        return;
    }
    for row in 0..expected_height as usize {
        let Some(row_start) = row.checked_mul(actual.bytes_per_row) else {
            return;
        };
        let Some(padding_start) = row_start.checked_add(active_row_bytes) else {
            return;
        };
        let Some(row_end) = row_start.checked_add(actual.bytes_per_row) else {
            return;
        };
        let Some(padding) = actual.bytes.get(padding_start..row_end) else {
            continue;
        };
        if let Some(offset) = padding.iter().position(|byte| *byte != padding_sentinel) {
            violations.push(format!(
                "{label} row {row} padding changed at byte {}: expected sentinel {padding_sentinel}, observed {}",
                active_row_bytes + offset,
                padding[offset]
            ));
        }
    }
}

fn active_row_bytes(width: u32) -> Option<usize> {
    (width as usize).checked_mul(RGBA8_BYTES_PER_PIXEL)
}

fn quadrant_pixels() -> Vec<u8> {
    let mut pixels = Vec::with_capacity(
        QUADRANT_WIDTH as usize * QUADRANT_HEIGHT as usize * RGBA8_BYTES_PER_PIXEL,
    );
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

fn solid_pixels(width: u32, height: u32, color: [u8; RGBA8_BYTES_PER_PIXEL]) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(width as usize * height as usize * RGBA8_BYTES_PER_PIXEL);
    for _ in 0..width as usize * height as usize {
        pixels.extend_from_slice(&color);
    }
    pixels
}

fn require_equal<T>(violations: &mut Vec<String>, label: &str, actual: T, expected: T)
where
    T: fmt::Debug + PartialEq,
{
    if actual != expected {
        violations.push(format!(
            "{label} differs: expected {expected:?}, observed {actual:?}"
        ));
    }
}

fn finish(violations: Vec<String>) -> Result<(), GpuReadbackOracleError> {
    if violations.is_empty() {
        Ok(())
    } else {
        Err(GpuReadbackOracleError { violations })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_quadrants_and_untouched_padding_qualify() {
        let tight = quadrant_pixels();
        let observation = QuadrantReadbackObservation {
            tight: tight_projection(QUADRANT_WIDTH, QUADRANT_HEIGHT, tight.clone()),
            padded: padded_projection(QUADRANT_WIDTH, QUADRANT_HEIGHT, &tight, PADDED_ROW_BYTES),
        };

        qualify_quadrant_readback(&observation).expect("exact quadrant readback should qualify");
    }

    #[test]
    fn swapped_quadrant_color_is_rejected() {
        let mut tight = quadrant_pixels();
        tight[..RGBA8_BYTES_PER_PIXEL].copy_from_slice(&GREEN);
        let observation = QuadrantReadbackObservation {
            tight: tight_projection(QUADRANT_WIDTH, QUADRANT_HEIGHT, tight.clone()),
            padded: padded_projection(QUADRANT_WIDTH, QUADRANT_HEIGHT, &tight, PADDED_ROW_BYTES),
        };

        let error = qualify_quadrant_readback(&observation)
            .expect_err("a swapped quadrant color must not qualify");

        assert!(error
            .violations()
            .iter()
            .any(|violation| violation.contains("pixel differs at (0, 0)")));
    }

    #[test]
    fn changed_quadrant_padding_is_rejected() {
        let tight = quadrant_pixels();
        let mut padded =
            padded_projection(QUADRANT_WIDTH, QUADRANT_HEIGHT, &tight, PADDED_ROW_BYTES);
        padded.bytes[QUADRANT_WIDTH as usize * RGBA8_BYTES_PER_PIXEL] = 0;
        let observation = QuadrantReadbackObservation {
            tight: tight_projection(QUADRANT_WIDTH, QUADRANT_HEIGHT, tight),
            padded,
        };

        let error = qualify_quadrant_readback(&observation)
            .expect_err("changed row padding must not qualify");

        assert!(error
            .violations()
            .iter()
            .any(|violation| violation.contains("padding changed")));
    }

    #[test]
    fn tight_quadrant_tail_is_rejected() {
        let mut tight = quadrant_pixels();
        tight.push(PADDING_SENTINEL);
        let expected = quadrant_pixels();
        let observation = QuadrantReadbackObservation {
            tight: Rgba8ReadbackProjection {
                width: QUADRANT_WIDTH,
                height: QUADRANT_HEIGHT,
                bytes_per_row: QUADRANT_WIDTH as usize * RGBA8_BYTES_PER_PIXEL,
                bytes: tight,
            },
            padded: padded_projection(QUADRANT_WIDTH, QUADRANT_HEIGHT, &expected, PADDED_ROW_BYTES),
        };

        let error =
            qualify_quadrant_readback(&observation).expect_err("a tight tail must not qualify");

        assert!(error
            .violations()
            .iter()
            .any(|violation| violation.contains("total byte count")));
    }

    #[test]
    fn exact_resize_transition_qualifies() {
        let observation = exact_resize_observation();

        qualify_resize_readback(&observation).expect("exact resize transition should qualify");
    }

    #[test]
    fn stale_red_pixel_after_resize_is_rejected() {
        let mut observation = exact_resize_observation();
        observation.after_tight.bytes[..RGBA8_BYTES_PER_PIXEL].copy_from_slice(&RED);
        observation.after_padded.bytes[..RGBA8_BYTES_PER_PIXEL].copy_from_slice(&RED);

        let error = qualify_resize_readback(&observation)
            .expect_err("a stale pre-resize pixel must not qualify");

        assert!(error
            .violations()
            .iter()
            .any(|violation| violation.contains("post-resize tight readback pixel differs")));
    }

    #[test]
    fn stale_old_row_after_resize_is_rejected() {
        let mut observation = exact_resize_observation();
        observation.after_tight.bytes.extend_from_slice(&RED);

        let error = qualify_resize_readback(&observation)
            .expect_err("a stale pre-resize row tail must not qualify");

        assert!(error
            .violations()
            .iter()
            .any(|violation| violation.contains("post-resize tight readback total byte count")));
    }

    #[test]
    fn post_resize_padding_sentinel_change_is_rejected() {
        let mut observation = exact_resize_observation();
        let active_row_bytes = RESIZE_AFTER_WIDTH as usize * RGBA8_BYTES_PER_PIXEL;
        observation.after_padded.bytes[active_row_bytes] = BLUE[0];

        let error = qualify_resize_readback(&observation)
            .expect_err("a post-resize padding sentinel change must not qualify");

        assert!(error
            .violations()
            .iter()
            .any(|violation| violation.contains("post-resize padded readback row 0 padding")));
    }

    #[test]
    fn live_released_handle_is_rejected() {
        let mut observation = exact_resize_observation();
        observation.released_handle_invalid = false;

        let error = qualify_resize_readback(&observation)
            .expect_err("a released handle that remains live must not qualify");

        assert!(error
            .violations()
            .iter()
            .any(|violation| violation.contains("remained live")));
    }

    #[test]
    fn reused_replacement_handle_identity_is_rejected() {
        let mut observation = exact_resize_observation();
        observation.replacement_handle_distinct = false;

        let error = qualify_resize_readback(&observation)
            .expect_err("a replacement that reuses the released handle must not qualify");

        assert!(error
            .violations()
            .iter()
            .any(|violation| violation.contains("reused the released handle identity")));
    }

    #[test]
    fn self_reported_tight_pitch_cannot_masquerade_as_padded_readback() {
        let tight = quadrant_pixels();
        let observation = QuadrantReadbackObservation {
            tight: tight_projection(QUADRANT_WIDTH, QUADRANT_HEIGHT, tight.clone()),
            padded: tight_projection(QUADRANT_WIDTH, QUADRANT_HEIGHT, tight),
        };

        let error = qualify_quadrant_readback(&observation)
            .expect_err("a tight projection must not qualify as GPU row-padding evidence");

        assert!(error
            .violations()
            .iter()
            .any(|violation| violation.contains("padded row byte count")));
    }

    fn exact_resize_observation() -> ResizeReadbackObservation {
        let before = solid_pixels(RESIZE_BEFORE_WIDTH, RESIZE_BEFORE_HEIGHT, RED);
        let after = solid_pixels(RESIZE_AFTER_WIDTH, RESIZE_AFTER_HEIGHT, BLUE);
        ResizeReadbackObservation {
            released_handle_invalid: true,
            replacement_handle_distinct: true,
            before_tight: tight_projection(
                RESIZE_BEFORE_WIDTH,
                RESIZE_BEFORE_HEIGHT,
                before.clone(),
            ),
            before_padded: padded_projection(
                RESIZE_BEFORE_WIDTH,
                RESIZE_BEFORE_HEIGHT,
                &before,
                PADDED_ROW_BYTES,
            ),
            after_tight: tight_projection(RESIZE_AFTER_WIDTH, RESIZE_AFTER_HEIGHT, after.clone()),
            after_padded: padded_projection(
                RESIZE_AFTER_WIDTH,
                RESIZE_AFTER_HEIGHT,
                &after,
                PADDED_ROW_BYTES,
            ),
        }
    }

    fn tight_projection(width: u32, height: u32, bytes: Vec<u8>) -> Rgba8ReadbackProjection {
        Rgba8ReadbackProjection {
            width,
            height,
            bytes_per_row: width as usize * RGBA8_BYTES_PER_PIXEL,
            bytes,
        }
    }

    fn padded_projection(
        width: u32,
        height: u32,
        tight: &[u8],
        bytes_per_row: usize,
    ) -> Rgba8ReadbackProjection {
        let active_row_bytes = width as usize * RGBA8_BYTES_PER_PIXEL;
        let mut bytes = vec![PADDING_SENTINEL; bytes_per_row * height as usize];
        for row in 0..height as usize {
            let tight_start = row * active_row_bytes;
            let padded_start = row * bytes_per_row;
            bytes[padded_start..padded_start + active_row_bytes]
                .copy_from_slice(&tight[tight_start..tight_start + active_row_bytes]);
        }
        Rgba8ReadbackProjection {
            width,
            height,
            bytes_per_row,
            bytes,
        }
    }
}
