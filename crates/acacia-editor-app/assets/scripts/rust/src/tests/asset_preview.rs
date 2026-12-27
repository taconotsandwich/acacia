use super::*;

#[test]
fn pointer_mapping_accounts_for_letterbox_scale_and_pan() {
    // 64x32 image inside 200x200 viewport at scale 2.0 and pan (10, -20).
    // fit = min(200/64, 200/32) * 2.0 = 3.125 * 2.0 = 6.25
    // drawn = (400, 200), origin = (-100 + 10, 0 - 20) = (-90, -20).
    let rect = sprite_preview_image_rect([200.0, 200.0], [64.0, 32.0], 2.0, [10.0, -20.0]).unwrap();
    assert_eq!(rect, [-90.0, -20.0, 400.0, 200.0]);

    // Image pixel (32, 16) sits at (-90 + 200, -20 + 100) = (110, 80).
    let px = sprite_preview_pointer_to_image([110.0, 80.0], [200.0, 200.0], [64.0, 32.0], 2.0, [10.0, -20.0]).unwrap();
    assert!((px[0] - 32.0).abs() < 1e-4);
    assert!((px[1] - 16.0).abs() < 1e-4);

    assert_eq!(
        sprite_preview_image_rect([0.0, 200.0], [64.0, 32.0], 1.0, [0.0, 0.0]),
        None
    );
    assert_eq!(
        sprite_preview_image_rect([200.0, 200.0], [64.0, 32.0], 0.0, [0.0, 0.0]),
        None
    );
}

#[test]
fn hit_test_prefers_pivot_then_borders_and_allows_zero_edge_pull() {
    let viewport = [256.0, 256.0];
    let image = [64.0, 64.0]; // fit = 4.0, origin = (0, 0)
    let guides = SpritePreviewGuides {
        border: [0.0, 0.0, 0.0, 0.0],
        pivot: [0.5, 0.5], // screen (128, 128)
    };

    // Pivot hits within 8 logical pixels, misses at 9.
    assert_eq!(
        sprite_preview_hit_test([134.0, 128.0], viewport, image, 1.0, [0.0, 0.0], guides),
        Some(SpritePreviewHandle::Pivot)
    );
    assert_eq!(
        sprite_preview_hit_test([137.0, 128.0], viewport, image, 1.0, [0.0, 0.0], guides),
        None
    );

    // Zero-pixel borders can be pulled inward directly from all four edges.
    assert_eq!(
        sprite_preview_hit_test([2.0, 100.0], viewport, image, 1.0, [0.0, 0.0], guides),
        Some(SpritePreviewHandle::BorderLeft)
    );
    assert_eq!(
        sprite_preview_hit_test([254.0, 100.0], viewport, image, 1.0, [0.0, 0.0], guides),
        Some(SpritePreviewHandle::BorderRight)
    );
    assert_eq!(
        sprite_preview_hit_test([100.0, 3.0], viewport, image, 1.0, [0.0, 0.0], guides),
        Some(SpritePreviewHandle::BorderTop)
    );
    assert_eq!(
        sprite_preview_hit_test([100.0, 253.0], viewport, image, 1.0, [0.0, 0.0], guides),
        Some(SpritePreviewHandle::BorderBottom)
    );

    // When pivot sits directly on top of a border line, pivot wins.
    let overlap = SpritePreviewGuides {
        border: [16.0, 0.0, 0.0, 0.0], // x_left = 64.0
        pivot: [0.25, 0.5],            // screen (64.0, 128.0)
    };
    assert_eq!(
        sprite_preview_hit_test([64.0, 128.0], viewport, image, 1.0, [0.0, 0.0], overlap),
        Some(SpritePreviewHandle::Pivot)
    );
    // Away from pivot along the same border line, BorderLeft hits.
    assert_eq!(
        sprite_preview_hit_test([64.0, 40.0], viewport, image, 1.0, [0.0, 0.0], overlap),
        Some(SpritePreviewHandle::BorderLeft)
    );
}

#[test]
fn drag_clamps_whole_pixel_borders_and_normalized_pivot() {
    let image = [32.0, 24.0];
    let start = SpritePreviewGuides {
        border: [4.0, 3.0, 10.0, 5.0],
        pivot: [0.5, 0.5],
    };

    // Left border rounds to whole pixels and cannot cross (w - right = 22).
    let left_mid = sprite_preview_apply_drag(SpritePreviewHandle::BorderLeft, [7.6, 12.0], image, start);
    assert_eq!(left_mid.border, [8.0, 3.0, 10.0, 5.0]);
    let left_clamped = sprite_preview_apply_drag(SpritePreviewHandle::BorderLeft, [30.0, 12.0], image, start);
    assert_eq!(left_clamped.border, [22.0, 3.0, 10.0, 5.0]);
    assert!(left_clamped.border[0] + left_clamped.border[2] <= image[0]);

    // Right border cannot cross (w - left = 28) or go negative.
    let right_clamped = sprite_preview_apply_drag(SpritePreviewHandle::BorderRight, [1.0, 12.0], image, start);
    assert_eq!(right_clamped.border, [4.0, 3.0, 28.0, 5.0]);
    let right_zero = sprite_preview_apply_drag(SpritePreviewHandle::BorderRight, [40.0, 12.0], image, start);
    assert_eq!(right_zero.border, [4.0, 3.0, 0.0, 5.0]);

    // Bottom and top borders round to whole pixels and satisfy bottom + top <= h.
    let bottom_clamped = sprite_preview_apply_drag(SpritePreviewHandle::BorderBottom, [16.0, 2.0], image, start);
    assert_eq!(bottom_clamped.border, [4.0, 19.0, 10.0, 5.0]);
    let top_clamped = sprite_preview_apply_drag(SpritePreviewHandle::BorderTop, [16.0, 30.0], image, start);
    assert_eq!(top_clamped.border, [4.0, 3.0, 10.0, 21.0]);

    // Pivot flips Y to bottom-left origin and clamps to [0..=1].
    let pivot_tl = sprite_preview_apply_drag(SpritePreviewHandle::Pivot, [-5.0, -5.0], image, start);
    assert_eq!(pivot_tl.pivot, [0.0, 1.0]);
    let pivot_br = sprite_preview_apply_drag(SpritePreviewHandle::Pivot, [99.0, 99.0], image, start);
    assert_eq!(pivot_br.pivot, [1.0, 0.0]);
    let pivot_q = sprite_preview_apply_drag(SpritePreviewHandle::Pivot, [8.0, 6.0], image, start);
    assert!((pivot_q.pivot[0] - 0.25).abs() < 1e-4);
    assert!((pivot_q.pivot[1] - 0.75).abs() < 1e-4);
}
