use super::*;
use crate::property::{BorderImageSliceValue, BorderImageWidthValue, Sides};

#[test]
fn browserquest_layout_and_stacking_properties_reach_computed_style() {
    let mut style = ComputedStyle::default();
    apply_property(
        &mut style,
        &CssProperty::LineHeight(crate::LineHeight::Px(24.0)),
    );
    apply_property(
        &mut style,
        &CssProperty::AlignSelf(Some(crate::AlignItems::Center)),
    );
    apply_property(
        &mut style,
        &CssProperty::Flex(1.0, 1.0, LengthPercentageAuto::Percent(0.0)),
    );
    apply_property(&mut style, &CssProperty::ZIndex(crate::ZIndex::Integer(20)));

    assert_eq!(style.line_height.resolve(style.font_size), 24.0);
    assert_eq!(style.align_self, Some(crate::AlignItems::Center));
    assert_eq!(style.flex_grow, 1.0);
    assert_eq!(style.flex_shrink, 1.0);
    assert_eq!(style.flex_basis, LengthPercentageAuto::Percent(0.0));
    assert_eq!(style.z_index.paint_order(), 20);
}

#[test]
fn border_image_longhands_flow_into_computed_style() {
    let mut style = ComputedStyle::default();
    apply_property(
        &mut style,
        &CssProperty::BorderImageSource("ui/panel.png".to_string()),
    );
    apply_property(
        &mut style,
        &CssProperty::BorderImageSlice(Sides::all(BorderImageSliceValue::Number(16.0)), true),
    );
    apply_property(
        &mut style,
        &CssProperty::BorderImageWidth(Sides::all(BorderImageWidthValue::Px(12.0))),
    );

    assert_eq!(style.border_image.source, "ui/panel.png");
    assert!(style.border_image.fill);
    assert_eq!(
        style.border_image.slice.top,
        BorderImageSliceValue::Number(16.0)
    );
    assert_eq!(
        style.border_image.width.left,
        BorderImageWidthValue::Px(12.0)
    );
}

#[test]
fn border_image_shorthand_replaces_whole_struct() {
    let mut style = ComputedStyle::default();
    // A prior longhand that the shorthand should reset.
    apply_property(
        &mut style,
        &CssProperty::BorderImageWidth(Sides::all(BorderImageWidthValue::Px(99.0))),
    );
    let bi = crate::property::BorderImage {
        source: "ui/frame.png".to_string(),
        slice: Sides::all(BorderImageSliceValue::Number(8.0)),
        ..Default::default()
    };
    apply_property(&mut style, &CssProperty::BorderImage(bi));

    assert_eq!(style.border_image.source, "ui/frame.png");
    // width reset back to initial `auto`, not the earlier 99px.
    assert_eq!(style.border_image.width.top, BorderImageWidthValue::Auto);
}

#[test]
fn background_fitting_longhands_reach_computed_style() {
    let mut style = ComputedStyle::default();
    let size = BackgroundSize::Contain;
    let position = BackgroundPosition {
        x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
        y: BackgroundPositionAxis::End(LengthPercentage::Px(8.0)),
    };
    let repeat = BackgroundRepeat {
        x: BackgroundRepeatStyle::NoRepeat,
        y: BackgroundRepeatStyle::Round,
    };

    apply_property(&mut style, &CssProperty::BackgroundSize(size));
    apply_property(&mut style, &CssProperty::BackgroundPosition(position));
    apply_property(&mut style, &CssProperty::BackgroundRepeat(repeat));

    assert_eq!(style.background_size, size);
    assert_eq!(style.background_position, position);
    assert_eq!(style.background_repeat, repeat);
}
