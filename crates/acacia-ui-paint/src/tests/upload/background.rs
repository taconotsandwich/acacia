use super::*;
use acacia_ui_api::UiBackgroundRepeatStyle;

use crate::instance::{
    UiBackgroundImageLayout, UiBackgroundPositionAxis, UiBackgroundSize, UiBackgroundSizeValue, UiImageGpuInstance,
    UiImageLength, UiImagePlacement,
};

fn resolve_background_for_test(
    layout: UiBackgroundImageLayout,
    area: [f32; 2],
    natural: [f32; 2],
) -> UiImageGpuInstance {
    let mut draw_list = UiDrawList::new();
    draw_list.image_instances = vec![UiImageDrawInstance {
        instance: UiTextInstance {
            position: [10.0, 20.0],
            size: area,
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            color: [1.0; 4],
        },
        placement: UiImagePlacement::Background(layout),
    }];
    draw_list.batches = vec![image_batch("image", 0, 1)];
    let mut resolved = HashMap::new();
    resolved.insert(
        UiImageSource::Asset("image".to_string()),
        ResolvedUiImage {
            uv_min: [0.2, 0.3],
            uv_max: [0.7, 0.9],
            size_px: natural,
        },
    );
    let mut output = Vec::new();
    resolved_ui_image_instances_into(&draw_list, &resolved, &HashMap::new(), &[], &mut output);
    output[0]
}

fn centered_no_repeat_layout(size: UiBackgroundSize) -> UiBackgroundImageLayout {
    UiBackgroundImageLayout {
        size,
        position: [
            UiBackgroundPositionAxis::Offset(UiImageLength::Percent(50.0)),
            UiBackgroundPositionAxis::Offset(UiImageLength::Percent(50.0)),
        ],
        repeat: [UiBackgroundRepeatStyle::NoRepeat, UiBackgroundRepeatStyle::NoRepeat],
    }
}

#[test]
fn background_contain_uses_natural_aspect_ratio_and_center_position() {
    let instance = resolve_background_for_test(
        centered_no_repeat_layout(UiBackgroundSize::Contain),
        [200.0, 100.0],
        [100.0, 100.0],
    );

    assert_eq!(instance.position, [10.0, 20.0]);
    assert_eq!(instance.size, [200.0, 100.0]);
    assert_eq!(instance.tile_size, [100.0, 100.0]);
    assert_eq!(instance.tile_origin, [50.0, 0.0]);
    assert_eq!(instance.repeat_mode, [0, 0]);
    assert_eq!(instance.uv_min, [0.2, 0.3]);
    assert_eq!(instance.uv_max, [0.7, 0.9]);
}

#[test]
fn background_cover_clips_centered_overscan_inside_original_quad() {
    let instance = resolve_background_for_test(
        centered_no_repeat_layout(UiBackgroundSize::Cover),
        [200.0, 100.0],
        [100.0, 100.0],
    );

    assert_eq!(instance.size, [200.0, 100.0]);
    assert_eq!(instance.tile_size, [200.0, 200.0]);
    assert_eq!(instance.tile_origin, [0.0, -50.0]);
}

#[test]
fn background_explicit_width_preserves_natural_aspect_for_auto_height() {
    let instance = resolve_background_for_test(
        centered_no_repeat_layout(UiBackgroundSize::Explicit {
            width: UiBackgroundSizeValue::Length(UiImageLength::Percent(50.0)),
            height: UiBackgroundSizeValue::Auto,
        }),
        [200.0, 120.0],
        [400.0, 200.0],
    );

    assert_eq!(instance.tile_size, [100.0, 50.0]);
    assert_eq!(instance.tile_origin, [50.0, 35.0]);
}

#[test]
fn background_repeat_modes_resolve_independently_per_axis() {
    let size = UiBackgroundSize::Explicit {
        width: UiBackgroundSizeValue::Length(UiImageLength::Px(30.0)),
        height: UiBackgroundSizeValue::Length(UiImageLength::Px(40.0)),
    };
    let instance = resolve_background_for_test(
        UiBackgroundImageLayout {
            size,
            position: [
                UiBackgroundPositionAxis::Offset(UiImageLength::Percent(50.0)),
                UiBackgroundPositionAxis::End(UiImageLength::Px(5.0)),
            ],
            repeat: [UiBackgroundRepeatStyle::Space, UiBackgroundRepeatStyle::NoRepeat],
        },
        [100.0, 100.0],
        [30.0, 40.0],
    );

    assert_eq!(instance.tile_origin, [0.0, 55.0]);
    assert!((instance.tile_spacing[0] - 5.0).abs() < 0.001);
    assert_eq!(instance.tile_spacing[1], 0.0);
    assert_eq!(instance.repeat_mode, [1, 0]);
}

#[test]
fn background_round_resizes_tiles_to_an_integral_axis_count() {
    let instance = resolve_background_for_test(
        UiBackgroundImageLayout {
            size: UiBackgroundSize::Explicit {
                width: UiBackgroundSizeValue::Length(UiImageLength::Px(30.0)),
                height: UiBackgroundSizeValue::Length(UiImageLength::Px(25.0)),
            },
            position: [
                UiBackgroundPositionAxis::Offset(UiImageLength::Percent(50.0)),
                UiBackgroundPositionAxis::Offset(UiImageLength::Percent(50.0)),
            ],
            repeat: [UiBackgroundRepeatStyle::Round, UiBackgroundRepeatStyle::Repeat],
        },
        [100.0, 80.0],
        [30.0, 25.0],
    );

    assert!((instance.tile_size[0] - 100.0 / 3.0).abs() < 0.001);
    assert_eq!(instance.tile_size[1], 25.0);
    assert_eq!(instance.tile_origin[0], 0.0);
    assert_eq!(instance.repeat_mode, [1, 1]);
}

/// Rounding down the vertical axis fits a whole number of rows the same way,
/// and a width left automatic follows the height the tile was rounded to, so
/// the tile keeps the image's proportions.
#[test]
fn background_round_resizes_rows_and_keeps_an_automatic_width_in_proportion() {
    let instance = resolve_background_for_test(
        UiBackgroundImageLayout {
            size: UiBackgroundSize::Explicit {
                width: UiBackgroundSizeValue::Auto,
                height: UiBackgroundSizeValue::Length(UiImageLength::Px(25.0)),
            },
            position: [
                UiBackgroundPositionAxis::Offset(UiImageLength::Percent(50.0)),
                UiBackgroundPositionAxis::Offset(UiImageLength::Percent(50.0)),
            ],
            repeat: [UiBackgroundRepeatStyle::Repeat, UiBackgroundRepeatStyle::Round],
        },
        [100.0, 80.0],
        [30.0, 25.0],
    );

    assert!(
        (instance.tile_size[1] - 80.0 / 3.0).abs() < 0.001,
        "three rows of 25 are the nearest whole count to 80: {:?}",
        instance.tile_size
    );
    assert!(
        (instance.tile_size[0] - 32.0).abs() < 0.001,
        "the automatic width grows with the height: {:?}",
        instance.tile_size
    );
    assert_eq!(instance.repeat_mode, [1, 1]);
}

/// A background that does not repeat is one image with edges of its own, and
/// lands on whole pixels like a replaced image does. A repeating axis is a
/// pattern with no edge to land, and keeps the offset its position gives it.
#[test]
fn background_lands_on_whole_pixels_only_on_an_axis_that_does_not_repeat() {
    let instance = resolve_background_for_test(
        UiBackgroundImageLayout {
            size: UiBackgroundSize::Explicit {
                width: UiBackgroundSizeValue::Length(UiImageLength::Px(30.0)),
                height: UiBackgroundSizeValue::Length(UiImageLength::Px(40.0)),
            },
            position: [
                UiBackgroundPositionAxis::Offset(UiImageLength::Percent(50.0)),
                UiBackgroundPositionAxis::Offset(UiImageLength::Percent(50.0)),
            ],
            repeat: [UiBackgroundRepeatStyle::Repeat, UiBackgroundRepeatStyle::NoRepeat],
        },
        [101.0, 101.0],
        [30.0, 40.0],
    );

    assert_eq!(instance.tile_origin, [35.5, 31.0]);
    assert_eq!(instance.tile_size, [30.0, 40.0]);
}
