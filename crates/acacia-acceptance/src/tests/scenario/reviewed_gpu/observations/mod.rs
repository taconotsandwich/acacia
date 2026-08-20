
use super::*;

#[test]
fn quadrant_projection_preserves_layout_pixel_tail_and_padding_mismatches() {
    let pixels = quadrant_reference();
    let mut observation = QuadrantReadbackObservation {
        tight: tight_projection(QUADRANT_WIDTH, QUADRANT_HEIGHT, pixels.clone()),
        padded: padded_projection(QUADRANT_WIDTH, QUADRANT_HEIGHT, &pixels, PADDED_ROW_BYTES),
    };
    observation.tight.width += 1;
    observation.tight.bytes.push(PADDING_SENTINEL);
    observation.padded.bytes[active_row_bytes(QUADRANT_WIDTH)] = 0;

    let projected = quadrant(&observation);

    assert_eq!(
        value(&projected, "readback.width"),
        &ObservationValue::U64(9)
    );
    assert_eq!(
        value(&projected, "readback.row-layout"),
        &ObservationValue::Text("tight=9x6@32 bytes; padded=8x6@256 bytes".to_owned())
    );
    assert_eq!(
        value(&projected, "readback.active-pixels"),
        &ObservationValue::Text("tight-match=false; padded-match=true".to_owned())
    );
    assert_eq!(
        value(&projected, "tight.trailing-byte-count"),
        &ObservationValue::U64(1)
    );
    assert_eq!(
        value(&projected, "padded.padding-bytes"),
        &ObservationValue::Text("layout-complete=true; changed-padding-byte-count=1".to_owned())
    );
}

#[test]
fn resize_projection_preserves_handle_dimension_and_stale_byte_mismatches() {
    let before = solid_reference(RESIZE_BEFORE_WIDTH, RESIZE_BEFORE_HEIGHT, RED);
    let after = solid_reference(RESIZE_AFTER_WIDTH, RESIZE_AFTER_HEIGHT, BLUE);
    let mut observation = ResizeReadbackObservation {
        released_handle_invalid: false,
        replacement_handle_distinct: false,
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
    };
    observation.after_tight.width -= 1;
    observation.after_tight.height += 1;
    observation.after_tight.bytes[..BYTES_PER_PIXEL].copy_from_slice(&RED);
    let extended_length =
        observation.after_tight.bytes.len() + active_row_bytes(RESIZE_AFTER_WIDTH);
    observation.after_tight.bytes.resize(extended_length, 0);
    observation.after_padded.bytes[active_row_bytes(RESIZE_AFTER_WIDTH)] = 0;

    let projected = resize(&observation);

    assert_eq!(
        value(&projected, "released-handle.state"),
        &ObservationValue::Text("live".to_owned())
    );
    assert_eq!(
        value(&projected, "replacement-handle.identity"),
        &ObservationValue::Text("reused the released handle".to_owned())
    );
    assert_eq!(
        value(&projected, "replacement.width"),
        &ObservationValue::U64(6)
    );
    assert_eq!(
        value(&projected, "replacement.height"),
        &ObservationValue::U64(3)
    );
    assert_eq!(
        value(&projected, "replacement.active-pixels"),
        &ObservationValue::Text(
            "pre-red-tight=true; pre-red-padded=true; replacement-blue-tight=false; \
                 replacement-blue-padded=false"
                .to_owned()
        )
    );
    assert_eq!(
        value(&projected, "replacement.old-row-count"),
        &ObservationValue::U64(1)
    );
    assert_eq!(
        value(&projected, "replacement.red-pixel-count"),
        &ObservationValue::U64(1)
    );
    assert_eq!(
        value(&projected, "replacement.tight-tail-byte-count"),
        &ObservationValue::U64(28)
    );
    assert_eq!(
        value(&projected, "replacement.padding-byte-change-count"),
        &ObservationValue::U64(1)
    );
}

fn tight_projection(width: u32, height: u32, bytes: Vec<u8>) -> Rgba8ReadbackProjection {
    Rgba8ReadbackProjection {
        width,
        height,
        bytes_per_row: active_row_bytes(width),
        bytes,
    }
}

fn padded_projection(
    width: u32,
    height: u32,
    tight: &[u8],
    bytes_per_row: usize,
) -> Rgba8ReadbackProjection {
    let row_bytes = active_row_bytes(width);
    let mut bytes = vec![PADDING_SENTINEL; bytes_per_row * height as usize];
    for row in 0..height as usize {
        let tight_start = row * row_bytes;
        let padded_start = row * bytes_per_row;
        bytes[padded_start..padded_start + row_bytes]
            .copy_from_slice(&tight[tight_start..tight_start + row_bytes]);
    }
    Rgba8ReadbackProjection {
        width,
        height,
        bytes_per_row,
        bytes,
    }
}

fn value<'a>(
    projected: &'a [(&str, ObservationUnit, ObservationValue)],
    id: &str,
) -> &'a ObservationValue {
    &projected
        .iter()
        .find(|(projected_id, _, _)| *projected_id == id)
        .unwrap()
        .2
}
