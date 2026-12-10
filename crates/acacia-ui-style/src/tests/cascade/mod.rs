use super::*;
use crate::custom::CustomProperties;
use crate::property::{BorderImageSliceValue, BorderImageWidthValue, Sides};
use crate::units;
use acacia_ui_api::UiBackgroundRepeatStyle;

#[test]
fn browserquest_layout_and_stacking_properties_reach_computed_style() {
    let mut style = ComputedStyle::default();
    registry::apply(&mut style, &CssProperty::LineHeight(crate::LineHeight::Px(24.0)));
    registry::apply(&mut style, &CssProperty::AlignSelf(Some(crate::AlignItems::Center)));
    registry::apply(&mut style, &CssProperty::FlexGrow(1.0));
    registry::apply(&mut style, &CssProperty::FlexShrink(1.0));
    registry::apply(&mut style, &CssProperty::FlexBasis(LengthPercentageAuto::Percent(0.0)));
    registry::apply(&mut style, &CssProperty::ZIndex(crate::ZIndex::Integer(20)));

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
    registry::apply(&mut style, &CssProperty::BorderImageSource("ui/panel.png".to_string()));
    registry::apply(
        &mut style,
        &CssProperty::BorderImageSlice((Sides::all(BorderImageSliceValue::Number(16.0)), true)),
    );
    registry::apply(
        &mut style,
        &CssProperty::BorderImageWidth(Sides::all(BorderImageWidthValue::Px(12.0))),
    );

    assert_eq!(style.border_image.source, "ui/panel.png");
    assert!(style.border_image.fill);
    assert_eq!(style.border_image.slice.top, BorderImageSliceValue::Number(16.0));
    assert_eq!(style.border_image.width.left, BorderImageWidthValue::Px(12.0));
}

/// Apply every longhand the first rule of `css` declares, in cascade order.
fn cascade_rule(css: &str) -> ComputedStyle {
    let sheet = crate::parser::parse_stylesheet(css).expect("test css must parse");
    let mut style = ComputedStyle::default();
    for declaration in &sheet.rules[0].declarations {
        registry::apply(
            &mut style,
            &declaration
                .value
                .compute(&CustomProperties::default(), &units::Context::default())
                .unwrap()
                .value,
        );
    }
    style
}

#[test]
fn border_image_shorthand_expansion_resets_unspecified_longhands() {
    let mut style = ComputedStyle::default();
    // A prior longhand that the shorthand's expansion must reset.
    registry::apply(
        &mut style,
        &CssProperty::BorderImageWidth(Sides::all(BorderImageWidthValue::Px(99.0))),
    );

    let sheet =
        crate::parser::parse_stylesheet(".x { border-image: url(\"ui/frame.png\") 8; }").expect("test css must parse");
    for declaration in &sheet.rules[0].declarations {
        registry::apply(
            &mut style,
            &declaration
                .value
                .compute(&CustomProperties::default(), &units::Context::default())
                .unwrap()
                .value,
        );
    }

    assert_eq!(style.border_image.source, "ui/frame.png");
    assert_eq!(style.border_image.slice.top, BorderImageSliceValue::Number(8.0));
    // width unspecified in the shorthand -> reset to initial `auto`, not 99px.
    assert_eq!(style.border_image.width.top, BorderImageWidthValue::Auto);
}

#[test]
fn a_longhand_after_a_shorthand_wins_and_one_before_it_loses() {
    let style = cascade_rule(".x { margin: 4px; margin-left: 10px; }");
    assert_eq!(style.margin.left, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.top, LengthPercentageAuto::Px(4.0));

    let style = cascade_rule(".x { margin-left: 10px; margin: 4px; }");
    assert_eq!(style.margin.left, LengthPercentageAuto::Px(4.0));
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
        x: UiBackgroundRepeatStyle::NoRepeat,
        y: UiBackgroundRepeatStyle::Round,
    };

    registry::apply(&mut style, &CssProperty::BackgroundSize(vec![size]));
    registry::apply(&mut style, &CssProperty::BackgroundPosition(vec![position]));
    registry::apply(&mut style, &CssProperty::BackgroundRepeat(vec![repeat]));

    assert_eq!(style.background_size, vec![size]);
    assert_eq!(style.background_position, vec![position]);
    assert_eq!(style.background_repeat, vec![repeat]);

    // Multi-layer background declarations cascade cleanly as complete lists.
    let layered_sheet = crate::parser::parse_stylesheet(
        ".x { background-image: linear-gradient(red, blue), url(\"top.png\"); \
              background-clip: content-box, padding-box; background-origin: padding-box; } \
         .x { background-image: url(\"a.png\"), linear-gradient(green, yellow), none; }",
    )
    .expect("test css must parse");
    let (layered, diags) = cascade(
        layered_sheet
            .rules
            .iter()
            .flat_map(|rule| rule.declarations.iter())
            .enumerate()
            .map(|(i, d)| MatchedDeclaration {
                value: &d.value,
                important: false,
                specificity: 10,
                source_order: i,
                origin: CascadeOrigin::Author,
                replaceable_ua_control: false,
            })
            .collect(),
        None,
        StyleContext::on(MediaEnvironment::default()),
    );
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(layered.background_image.len(), 3);
    assert_eq!(layered.background_image[0], BackgroundImage::Url("a.png".to_owned()));
    assert!(matches!(layered.background_image[1], BackgroundImage::Gradient(_)));
    assert_eq!(layered.background_image[2], BackgroundImage::None);
    assert_eq!(
        layered.background_clip,
        vec![BackgroundBox::ContentBox, BackgroundBox::PaddingBox]
    );
    assert_eq!(layered.background_origin, vec![BackgroundBox::PaddingBox]);
}

/// `gap` is a shorthand, so the two axes it writes are ordinary longhands the
/// cascade can override one at a time.
#[test]
fn axis_gaps_and_align_content_reach_computed_style() {
    let style = cascade_rule(".x { gap: 4px 8px; align-content: space-between; }");
    assert_eq!(style.row_gap, LengthPercentage::Px(4.0));
    assert_eq!(style.column_gap, LengthPercentage::Px(8.0));
    assert_eq!(style.align_content, AlignContent::SpaceBetween);

    let style = cascade_rule(".x { gap: 4px; column-gap: 20%; }");
    assert_eq!(style.row_gap, LengthPercentage::Px(4.0));
    assert_eq!(style.column_gap, LengthPercentage::Percent(20.0));

    let style = cascade_rule(".x { column-gap: 20%; gap: 4px; }");
    assert_eq!(style.column_gap, LengthPercentage::Px(4.0));
}

/// The initial `box-sizing` is CSS's `content-box`, not the `border-box` the
/// layout backend defaults to, so an unstyled box measures its content.
#[test]
fn box_sizing_and_aspect_ratio_reach_computed_style() {
    let initial = ComputedStyle::default();
    assert_eq!(initial.box_sizing, BoxSizing::ContentBox);
    assert_eq!(initial.aspect_ratio, None);

    let style = cascade_rule(".x { box-sizing: border-box; aspect-ratio: 16 / 9; }");
    assert_eq!(style.box_sizing, BoxSizing::BorderBox);
    let ratio = style.aspect_ratio.expect("a ratio reaches the computed style");
    assert!((ratio - 16.0 / 9.0).abs() < 1e-6, "got {ratio}");

    // `auto` is the absence of a ratio, so a later declaration clears an
    // earlier one rather than layering a second ratio on the box.
    let style = cascade_rule(".x { aspect-ratio: 16 / 9; aspect-ratio: auto; }");
    assert_eq!(style.aspect_ratio, None);
}

/// The initial implicit-track size is the one-entry list `auto`, so an
/// unstyled grid still has a size to give a track it creates on demand.
#[test]
fn implicit_track_sizes_reach_computed_style() {
    let initial = ComputedStyle::default();
    assert_eq!(initial.grid_auto_columns, vec![TrackSize::single(TrackBreadth::Auto)]);
    assert_eq!(initial.grid_auto_rows, vec![TrackSize::single(TrackBreadth::Auto)]);

    let style = cascade_rule(".x { grid-auto-columns: 40px 80px; grid-auto-rows: min-content; }");
    assert_eq!(
        style.grid_auto_columns,
        vec![
            TrackSize::single(TrackBreadth::Px(40.0)),
            TrackSize::single(TrackBreadth::Px(80.0))
        ]
    );
    assert_eq!(style.grid_auto_rows, vec![TrackSize::single(TrackBreadth::MinContent)]);

    // The lists replace rather than accumulate, and the explicit template is
    // left alone by a declaration about the implicit tracks.
    let style = cascade_rule(".x { grid-template-rows: 10px; grid-auto-rows: 1fr; grid-auto-rows: 2fr; }");
    assert_eq!(
        style.grid_template_rows,
        vec![TrackComponent::Single(TrackSize::single(TrackBreadth::Px(10.0)))]
    );
    assert_eq!(style.grid_auto_rows, vec![TrackSize::single(TrackBreadth::Fr(2.0))]);
}

/// A box states nothing about its grid placement until an author does, so the
/// initial value of both axes is `auto` and automatic placement owns them.
#[test]
fn automatic_placement_and_flow_reach_computed_style() {
    let initial = ComputedStyle::default();
    assert_eq!(initial.grid_column.start, None);
    assert_eq!(initial.grid_column.end, None);
    assert_eq!(initial.grid_row.start, None);
    assert_eq!(initial.grid_row.end, None);
    assert_eq!(initial.grid_auto_flow, crate::GridAutoFlow::Row);

    // Naming one line pins that edge and leaves the other automatic, which is
    // what makes an item span one track from the line it names.
    let style = cascade_rule(".x { grid-column: 3; grid-row: 2 / 4; }");
    assert_eq!(style.grid_column.start, Some(3));
    assert_eq!(style.grid_column.end, None);
    assert_eq!(style.grid_row.start, Some(2));
    assert_eq!(style.grid_row.end, Some(4));

    // `auto` gives an edge back to automatic placement.
    let style = cascade_rule(".x { grid-column: 3; grid-column: auto; }");
    assert_eq!(style.grid_column.start, None);
    assert_eq!(style.grid_column.end, None);

    // Individual edge longhands override one end of a shorthand placement.
    let style = cascade_rule(".x { grid-column: 1 / 4; grid-column-end: 3; grid-row-start: 2; }");
    assert_eq!(style.grid_column.start, Some(1));
    assert_eq!(style.grid_column.end, Some(3));
    assert_eq!(style.grid_row.start, Some(2));
    assert_eq!(style.grid_row.end, None);

    let style = cascade_rule(".x { grid-auto-flow: column dense; }");
    assert_eq!(style.grid_auto_flow, crate::GridAutoFlow::ColumnDense);
}

#[test]
fn important_inverts_user_agent_and_author_while_presentation_wins_all() {
    let decl = |value, origin, important, specificity, source_order| MatchedDeclaration {
        value,
        important,
        specificity,
        source_order,
        origin,
        replaceable_ua_control: false,
    };
    let d1 = crate::specified::presentation_declarations("opacity", "0.1").unwrap();
    let d2 = crate::specified::presentation_declarations("opacity", "0.2").unwrap();
    let d3 = crate::specified::presentation_declarations("opacity", "0.3").unwrap();
    let d4 = crate::specified::presentation_declarations("opacity", "0.4").unwrap();
    let d5 = crate::specified::presentation_declarations("opacity", "0.5").unwrap();
    let ua_normal = decl(&d1[0].value, CascadeOrigin::UserAgent, false, 100, 0);
    let author_normal = decl(&d2[0].value, CascadeOrigin::Author, false, 1, 1);
    let author_important = decl(&d3[0].value, CascadeOrigin::Author, true, 1, 2);
    let ua_important = decl(&d4[0].value, CascadeOrigin::UserAgent, true, 1, 3);
    let presentation_normal = decl(&d5[0].value, CascadeOrigin::Presentation, false, 1, 4);

    assert!(ua_normal.weight() < author_normal.weight());
    assert!(author_normal.weight() < author_important.weight());
    assert!(author_important.weight() < ua_important.weight());
    assert!(ua_important.weight() < presentation_normal.weight());
}

#[test]
fn revert_rolls_back_to_lower_origin_or_unsets() {
    let ua_display = crate::specified::presentation_declarations("display", "flex").unwrap();
    let author_display = crate::specified::presentation_declarations("display", "grid").unwrap();
    let author_revert = crate::specified::presentation_declarations("display", "revert").unwrap();
    let pres_revert = crate::specified::presentation_declarations("display", "revert").unwrap();
    let decl = |value, specificity, source_order, origin| MatchedDeclaration {
        value,
        important: false,
        specificity,
        source_order,
        origin,
        replaceable_ua_control: false,
    };

    // Author revert rolls back to UA declaration, ignoring earlier Author rules.
    let (style, _) = cascade(
        vec![
            decl(&ua_display[0].value, 1, 0, CascadeOrigin::UserAgent),
            decl(&author_display[0].value, 10, 1, CascadeOrigin::Author),
            decl(&author_revert[0].value, 20, 2, CascadeOrigin::Author),
        ],
        None,
        StyleContext::on(MediaEnvironment::default()),
    );
    assert_eq!(style.display, Display::Flex);

    // Presentation revert rolls back to Author declaration.
    let (style, _) = cascade(
        vec![
            decl(&ua_display[0].value, 1, 0, CascadeOrigin::UserAgent),
            decl(&author_display[0].value, 10, 1, CascadeOrigin::Author),
            decl(&pres_revert[0].value, u32::MAX, 2, CascadeOrigin::Presentation),
        ],
        None,
        StyleContext::on(MediaEnvironment::default()),
    );
    assert_eq!(style.display, Display::Grid);
}

#[test]
fn currentcolor_resolves_across_color_properties_and_custom_mixes() {
    use crate::parser::parse_inline_style;
    use crate::property::{AutoColor, BackgroundImage, ColorOrCurrent, TextShadow};
    use crate::specified::presentation_declarations;
    use acacia_core::Color;

    // Parent provides `color: red`; child sets `color: currentcolor` (keeps parent's color)
    // plus properties referencing `currentcolor` directly and inside functions.
    let parent_decls = parse_inline_style("color: #ff0000; border: 2px solid;");
    let (parent_style, diags) = cascade(
        parent_decls
            .iter()
            .enumerate()
            .map(|(i, d)| MatchedDeclaration {
                value: &d.value,
                important: false,
                specificity: 10,
                source_order: i,
                origin: CascadeOrigin::Author,
                replaceable_ua_control: false,
            })
            .collect(),
        None,
        StyleContext::on(MediaEnvironment::default()),
    );
    assert!(diags.is_empty());
    assert!((parent_style.color.r - 1.0).abs() < 1e-4);
    assert!((parent_style.border_color.top.r - 1.0).abs() < 1e-4);
    assert_eq!(parent_style.border_color_current, Sides::all(true));

    let child_decls = parse_inline_style(
        "color: currentcolor; background-color: currentcolor; fill: currentcolor; \
         accent-color: currentcolor; box-shadow: 0 2px 4px currentcolor; \
         text-shadow: 1px 2px currentcolor; \
         border-color: color-mix(in srgb, currentcolor 50%, white); \
         background-image: linear-gradient(currentcolor, black);",
    );
    let (child_style, diags) = cascade(
        child_decls
            .iter()
            .enumerate()
            .map(|(i, d)| MatchedDeclaration {
                value: &d.value,
                important: false,
                specificity: 10,
                source_order: i,
                origin: CascadeOrigin::Author,
                replaceable_ua_control: false,
            })
            .collect(),
        Some(&parent_style),
        StyleContext::on(MediaEnvironment::default()),
    );
    assert!(diags.is_empty(), "{diags:?}");
    assert!((child_style.background_color.r - 1.0).abs() < 1e-4);
    assert!((child_style.fill.resolve(child_style.color).r - 1.0).abs() < 1e-4);
    assert!(matches!(child_style.accent_color, AutoColor::Color(c) if (c.r - 1.0).abs() < 1e-4));
    assert_eq!(child_style.box_shadow.len(), 1);
    assert!((child_style.box_shadow[0].color.r - 1.0).abs() < 1e-4);
    assert!(matches!(
        child_style.text_shadow,
        TextShadow::Offset { color, .. } if (color.r - 1.0).abs() < 1e-4
    ));
    assert!((child_style.border_color.top.r - 1.0).abs() < 1e-4);
    assert!((child_style.border_color.top.g - 0.5).abs() < 0.02);
    assert_eq!(child_style.border_color_current, Sides::all(false));
    if let [BackgroundImage::Gradient(g)] = child_style.background_image.as_slice() {
        assert!((g.stops[0].color.r - 1.0).abs() < 1e-4);
    } else {
        panic!("expected gradient");
    }

    // `var(--c)` holding symbolic `currentcolor` evaluates against child's own `color`.
    let var_parent_decls = parse_inline_style("--tint: currentcolor; color: red;");
    let (var_parent, _) = cascade(
        var_parent_decls
            .iter()
            .enumerate()
            .map(|(i, d)| MatchedDeclaration {
                value: &d.value,
                important: false,
                specificity: 10,
                source_order: i,
                origin: CascadeOrigin::Author,
                replaceable_ua_control: false,
            })
            .collect(),
        None,
        StyleContext::on(MediaEnvironment::default()),
    );
    let var_child_decls = parse_inline_style("color: #0000ff; background-color: var(--tint);");
    let (var_child, var_diags) = cascade(
        var_child_decls
            .iter()
            .enumerate()
            .map(|(i, d)| MatchedDeclaration {
                value: &d.value,
                important: false,
                specificity: 10,
                source_order: i,
                origin: CascadeOrigin::Author,
                replaceable_ua_control: false,
            })
            .collect(),
        Some(&var_parent),
        StyleContext::on(MediaEnvironment::default()),
    );
    assert!(var_diags.is_empty(), "{var_diags:?}");
    assert!((var_child.background_color.b - 1.0).abs() < 1e-4);

    // Invalid property with `currentcolor` is still refused eagerly.
    assert!(presentation_declarations("width", "currentcolor").is_err());
    assert!(presentation_declarations("background-color", "currentcolor garbage").is_err());
    assert!(presentation_declarations("border-top-color", "currentcolor").is_ok());
    let _ = Color::BLACK;
    let _ = ColorOrCurrent::CurrentColor;
}
