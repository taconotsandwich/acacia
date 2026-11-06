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

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("pixel differs at (0, 0)"))
    );
}

#[test]
fn changed_quadrant_padding_is_rejected() {
    let tight = quadrant_pixels();
    let mut padded = padded_projection(QUADRANT_WIDTH, QUADRANT_HEIGHT, &tight, PADDED_ROW_BYTES);
    padded.bytes[QUADRANT_WIDTH as usize * RGBA8_BYTES_PER_PIXEL] = 0;
    let observation = QuadrantReadbackObservation {
        tight: tight_projection(QUADRANT_WIDTH, QUADRANT_HEIGHT, tight),
        padded,
    };

    let error =
        qualify_quadrant_readback(&observation).expect_err("changed row padding must not qualify");

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("padding changed"))
    );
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

    let error = qualify_quadrant_readback(&observation).expect_err("a tight tail must not qualify");

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("total byte count"))
    );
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

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("post-resize tight readback pixel differs"))
    );
}

#[test]
fn stale_old_row_after_resize_is_rejected() {
    let mut observation = exact_resize_observation();
    observation.after_tight.bytes.extend_from_slice(&RED);

    let error = qualify_resize_readback(&observation)
        .expect_err("a stale pre-resize row tail must not qualify");

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("post-resize tight readback total byte count"))
    );
}

#[test]
fn post_resize_padding_sentinel_change_is_rejected() {
    let mut observation = exact_resize_observation();
    let active_row_bytes = RESIZE_AFTER_WIDTH as usize * RGBA8_BYTES_PER_PIXEL;
    observation.after_padded.bytes[active_row_bytes] = BLUE[0];

    let error = qualify_resize_readback(&observation)
        .expect_err("a post-resize padding sentinel change must not qualify");

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("post-resize padded readback row 0 padding"))
    );
}

#[test]
fn live_released_handle_is_rejected() {
    let mut observation = exact_resize_observation();
    observation.released_handle_invalid = false;

    let error = qualify_resize_readback(&observation)
        .expect_err("a released handle that remains live must not qualify");

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("remained live"))
    );
}

#[test]
fn reused_replacement_handle_identity_is_rejected() {
    let mut observation = exact_resize_observation();
    observation.replacement_handle_distinct = false;

    let error = qualify_resize_readback(&observation)
        .expect_err("a replacement that reuses the released handle must not qualify");

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("reused the released handle identity"))
    );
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

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("padded row byte count"))
    );
}

fn exact_resize_observation() -> ResizeReadbackObservation {
    let before = solid_pixels(RESIZE_BEFORE_WIDTH, RESIZE_BEFORE_HEIGHT, RED);
    let after = solid_pixels(RESIZE_AFTER_WIDTH, RESIZE_AFTER_HEIGHT, BLUE);
    ResizeReadbackObservation {
        released_handle_invalid: true,
        replacement_handle_distinct: true,
        before_tight: tight_projection(RESIZE_BEFORE_WIDTH, RESIZE_BEFORE_HEIGHT, before.clone()),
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
