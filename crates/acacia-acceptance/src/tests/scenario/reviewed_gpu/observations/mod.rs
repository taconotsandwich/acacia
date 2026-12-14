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

    assert_eq!(projected.width, 9);
    assert_eq!(
        projected.row_layout.as_ref().map_err(String::as_str),
        Err("tight=9x6@32 bytes; padded=8x6@256 bytes")
    );
    assert_eq!(
        projected.active_pixels.as_ref().map_err(String::as_str),
        Err("tight-match=false; padded-match=true")
    );
    assert_eq!(projected.tight_trailing_bytes, 1);
    assert_eq!(
        projected.padding_integrity.as_ref().map_err(String::as_str),
        Err("layout-complete=true; changed-padding-byte-count=1")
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
        before_padded: padded_projection(RESIZE_BEFORE_WIDTH, RESIZE_BEFORE_HEIGHT, &before, PADDED_ROW_BYTES),
        after_tight: tight_projection(RESIZE_AFTER_WIDTH, RESIZE_AFTER_HEIGHT, after.clone()),
        after_padded: padded_projection(RESIZE_AFTER_WIDTH, RESIZE_AFTER_HEIGHT, &after, PADDED_ROW_BYTES),
    };
    observation.after_tight.width -= 1;
    observation.after_tight.height += 1;
    observation.after_tight.bytes[..BYTES_PER_PIXEL].copy_from_slice(&RED);
    let extended_length = observation.after_tight.bytes.len() + active_row_bytes(RESIZE_AFTER_WIDTH);
    observation.after_tight.bytes.resize(extended_length, 0);
    observation.after_padded.bytes[active_row_bytes(RESIZE_AFTER_WIDTH)] = 0;

    let projected = resize(&observation);

    assert!(!projected.released_handle_invalid);
    assert!(!projected.replacement_handle_distinct);
    assert_eq!(projected.width, 6);
    assert_eq!(projected.height, 3);
    assert_eq!(
        projected.active_pixels.as_ref().map_err(String::as_str),
        Err(
            "pre-red-tight=true; pre-red-padded=true; replacement-blue-tight=false; \
             replacement-blue-padded=false"
        )
    );
    assert_eq!(projected.old_rows, 1);
    assert_eq!(projected.red_pixels, 1);
    assert_eq!(projected.tight_tail, 28);
    assert_eq!(projected.padding_changes, 1);
}

fn tight_projection(width: u32, height: u32, bytes: Vec<u8>) -> Rgba8ReadbackProjection {
    Rgba8ReadbackProjection {
        width,
        height,
        bytes_per_row: active_row_bytes(width),
        bytes,
    }
}

fn padded_projection(width: u32, height: u32, tight: &[u8], bytes_per_row: usize) -> Rgba8ReadbackProjection {
    let row_bytes = active_row_bytes(width);
    let mut bytes = vec![PADDING_SENTINEL; bytes_per_row * height as usize];
    for row in 0..height as usize {
        let tight_start = row * row_bytes;
        let padded_start = row * bytes_per_row;
        bytes[padded_start..padded_start + row_bytes].copy_from_slice(&tight[tight_start..tight_start + row_bytes]);
    }
    Rgba8ReadbackProjection {
        width,
        height,
        bytes_per_row,
        bytes,
    }
}
