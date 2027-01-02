use super::*;
use crate::custom::CustomProperties;
use crate::property::{BorderImageSliceValue, BorderImageWidthValue, Sides};
use crate::units;
use acacia_core::engine::EntityBits;
use acacia_text::{FontUnitMetrics, UnicodeBidi};
use acacia_ui_api::UIBackgroundRepeatStyle;

mod layers;

#[test]
fn browserquest_layout_and_stacking_properties_reach_computed_style() {
    let mut style = ComputedStyle::default();
    registry::apply(&mut style, &CssProperty::LineHeight(crate::LineHeight::Px(24.0)));
    registry::apply(&mut style, &CssProperty::AlignSelf(Some(crate::AlignItems::Center)));
    registry::apply(&mut style, &CssProperty::FlexGrow(1.0));
    registry::apply(&mut style, &CssProperty::FlexShrink(1.0));
    registry::apply(&mut style, &CssProperty::FlexBasis(LengthPercentageAuto::Percent(0.0)));
    registry::apply(&mut style, &CssProperty::ZIndex(crate::ZIndex::Integer(20)));

    assert_eq!(
        style.line_height.resolve(style.font_size, FontUnitMetrics::default()),
        24.0
    );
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
        x: UIBackgroundRepeatStyle::NoRepeat,
        y: UIBackgroundRepeatStyle::Round,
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
                layer_rank: 1,
                specificity: [0, 0, 10],
                source_order: i,
                origin: CascadeOrigin::Author,
                gate: AppearanceGate::Always,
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
fn important_inverts_user_agent_and_author() {
    let decl = |value, origin, important, specificity, source_order| MatchedDeclaration {
        value,
        important,
        layer_rank: 1,
        specificity: [0, 0, specificity],
        source_order,
        origin,
        gate: AppearanceGate::Always,
    };
    let d1 = crate::parse_inline_style("opacity: 0.1");
    let d2 = crate::parse_inline_style("opacity: 0.2");
    let d3 = crate::parse_inline_style("opacity: 0.3");
    let d4 = crate::parse_inline_style("opacity: 0.4");
    let ua_normal = decl(&d1[0].value, CascadeOrigin::UserAgent, false, 100, 0);
    let author_normal = decl(&d2[0].value, CascadeOrigin::Author, false, 1, 1);
    let author_important = decl(&d3[0].value, CascadeOrigin::Author, true, 1, 2);
    let ua_important = decl(&d4[0].value, CascadeOrigin::UserAgent, true, 1, 3);

    assert!(ua_normal.weight() < author_normal.weight());
    assert!(author_normal.weight() < author_important.weight());
    assert!(author_important.weight() < ua_important.weight());
}

#[test]
fn revert_rolls_back_to_lower_origin_or_unsets() {
    let ua_display = crate::parse_inline_style("display: flex");
    let author_display = crate::parse_inline_style("display: grid");
    let author_revert = crate::parse_inline_style("display: revert");
    let decl = |value, specificity, source_order, origin| MatchedDeclaration {
        value,
        important: false,
        layer_rank: 1,
        specificity: [0, 0, specificity],
        source_order,
        origin,
        gate: AppearanceGate::Always,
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
}

#[test]
fn currentcolor_resolves_across_color_properties_and_custom_mixes() {
    use crate::parser::{parse_inline_style, parse_inline_style_with_diagnostics};
    use crate::property::{AutoColor, BackgroundImage, ColorOrCurrent, TextShadow};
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
                layer_rank: 1,
                specificity: [0, 0, 10],
                source_order: i,
                origin: CascadeOrigin::Author,
                gate: AppearanceGate::Always,
            })
            .collect(),
        None,
        StyleContext::on(MediaEnvironment::default()),
    );
    assert!(diags.is_empty());
    assert!((parent_style.color.r() - 1.0).abs() < 1e-4);
    assert!((parent_style.border_color.top.r() - 1.0).abs() < 1e-4);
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
                layer_rank: 1,
                specificity: [0, 0, 10],
                source_order: i,
                origin: CascadeOrigin::Author,
                gate: AppearanceGate::Always,
            })
            .collect(),
        Some(&parent_style),
        StyleContext::on(MediaEnvironment::default()),
    );
    assert!(diags.is_empty(), "{diags:?}");
    assert!((child_style.background_color.r() - 1.0).abs() < 1e-4);
    assert!((child_style.fill.resolve(child_style.color).r() - 1.0).abs() < 1e-4);
    assert!(matches!(child_style.accent_color, AutoColor::Color(c) if (c.r() - 1.0).abs() < 1e-4));
    assert_eq!(child_style.box_shadow.len(), 1);
    assert_eq!(child_style.box_shadow[0].color, ColorOrCurrent::CurrentColor);
    assert!((child_style.box_shadow[0].color.resolve(child_style.color).r() - 1.0).abs() < 1e-4);
    assert!(matches!(
        child_style.text_shadow,
        TextShadow::Offset { color, .. }
            if color == ColorOrCurrent::CurrentColor && (color.resolve(child_style.color).r() - 1.0).abs() < 1e-4
    ));
    assert!((child_style.border_color.top.r() - 1.0).abs() < 1e-4);
    assert!((child_style.border_color.top.g() - 0.5).abs() < 0.02);
    assert_eq!(child_style.border_color_current, Sides::all(false));
    if let [BackgroundImage::Gradient(g)] = child_style.background_image.as_slice() {
        assert!((g.stops[0].color.r() - 1.0).abs() < 1e-4);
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
                layer_rank: 1,
                specificity: [0, 0, 10],
                source_order: i,
                origin: CascadeOrigin::Author,
                gate: AppearanceGate::Always,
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
                layer_rank: 1,
                specificity: [0, 0, 10],
                source_order: i,
                origin: CascadeOrigin::Author,
                gate: AppearanceGate::Always,
            })
            .collect(),
        Some(&var_parent),
        StyleContext::on(MediaEnvironment::default()),
    );
    assert!(var_diags.is_empty(), "{var_diags:?}");
    assert!((var_child.background_color.b() - 1.0).abs() < 1e-4);

    // Invalid property with `currentcolor` is still refused eagerly.
    assert!(parse_inline_style_with_diagnostics("width: currentcolor").0.is_empty());
    assert!(
        parse_inline_style_with_diagnostics("background-color: currentcolor garbage")
            .0
            .is_empty()
    );
    assert_eq!(
        parse_inline_style_with_diagnostics("border-top-color: currentcolor")
            .0
            .len(),
        1
    );
    let _ = Color::BLACK;
    let _ = ColorOrCurrent::CurrentColor;
}

#[test]
fn border_and_outline_widths_default_to_medium_and_collapse_when_unstyled() {
    use crate::parser::parse_inline_style;

    let resolve_inline = |css: &str| {
        let decls = parse_inline_style(css);
        let matched = decls
            .iter()
            .enumerate()
            .map(|(i, d)| MatchedDeclaration {
                value: &d.value,
                important: d.important,
                layer_rank: 1,
                specificity: [0, 0, 10],
                source_order: i,
                origin: CascadeOrigin::Author,
                gate: AppearanceGate::Always,
            })
            .collect();
        cascade(matched, None, StyleContext::on(MediaEnvironment::default())).0
    };

    // Unstyled element: border-style and outline-style are `none`, so widths collapse to 0.
    let plain = resolve_inline("");
    assert_eq!(plain.border_width, Sides::all(LengthPercentage::Px(0.0)));
    assert_eq!(plain.outline_width, 0.0);

    // Explicit width with `none` or `hidden` style collapses to 0.
    let no_style = resolve_inline("border-width: 8px; outline-width: 6px;");
    assert_eq!(no_style.border_width, Sides::all(LengthPercentage::Px(0.0)));
    assert_eq!(no_style.outline_width, 0.0);

    let hidden = resolve_inline("border: 8px hidden red;");
    assert_eq!(hidden.border_width, Sides::all(LengthPercentage::Px(0.0)));

    // Style without width takes initial `medium` (3px).
    let style_only = resolve_inline("border-style: solid; outline-style: solid;");
    assert_eq!(style_only.border_width, Sides::all(LengthPercentage::Px(3.0)));
    assert_eq!(style_only.outline_width, 3.0);

    // Shorthand without width takes `medium` (3px).
    let shorthands = resolve_inline("border: solid red; outline: dashed blue;");
    assert_eq!(shorthands.border_width, Sides::all(LengthPercentage::Px(3.0)));
    assert_eq!(shorthands.outline_width, 3.0);

    // Shorthand with `none` followed by a side style restores `medium` on that side only.
    let overridden = resolve_inline("border: none; border-top-style: solid; outline: red; outline-style: solid;");
    assert_eq!(overridden.border_width.top, LengthPercentage::Px(3.0));
    assert_eq!(overridden.border_width.right, LengthPercentage::Px(0.0));
    assert_eq!(overridden.border_width.bottom, LengthPercentage::Px(0.0));
    assert_eq!(overridden.border_width.left, LengthPercentage::Px(0.0));
    assert_eq!(overridden.outline_width, 3.0);

    // `initial` resets to `medium` (3px) when styled.
    let reset = resolve_inline(
        "border: 10px solid red; border-top-width: initial; outline: 10px solid red; outline-width: initial;",
    );
    assert_eq!(reset.border_width.top, LengthPercentage::Px(3.0));
    assert_eq!(reset.border_width.right, LengthPercentage::Px(10.0));
    assert_eq!(reset.outline_width, 3.0);
}

#[test]
fn var_resolving_to_css_wide_keywords_acts_as_keyword_including_revert_and_all() {
    use crate::parser::parse_inline_style;

    let run = |ua_css: &str, author_css: &str, parent: Option<&ComputedStyle>| {
        let ua = parse_inline_style(ua_css);
        let author = parse_inline_style(author_css);
        let mut matched = Vec::new();
        let mut order = 0usize;
        for d in &ua {
            matched.push(MatchedDeclaration {
                value: &d.value,
                important: d.important,
                layer_rank: 1,
                specificity: [0, 0, 1],
                source_order: order,
                origin: CascadeOrigin::UserAgent,
                gate: AppearanceGate::Always,
            });
            order += 1;
        }
        for d in &author {
            matched.push(MatchedDeclaration {
                value: &d.value,
                important: d.important,
                layer_rank: 1,
                specificity: [0, 0, 10],
                source_order: order,
                origin: CascadeOrigin::Author,
                gate: AppearanceGate::Always,
            });
            order += 1;
        }
        cascade(matched, parent, StyleContext::on(MediaEnvironment::default()))
    };

    let (parent, parent_diags) = run(
        "",
        "color: #ff0000; display: flex; padding-top: 12px; direction: rtl; unicode-bidi: isolate;",
        None,
    );
    assert!(parent_diags.is_empty(), "{parent_diags:?}");

    // `initial`, `inherit`, `unset` via `var()` fallback and via custom property token.
    let (child, diags) = run(
        "",
        concat!(
            "--kw-inherit: var(--undef, inherit);",
            "--kw-initial: var(--undef, initial);",
            "--kw-unset: var(--undef, unset);",
            "color: #00ff00; color: var(--kw-initial);",
            "display: block; display: var(--kw-inherit);",
            "padding-top: 20px; padding-top: var(--kw-unset);",
            "font-weight: 700; font-weight: var(--undef, unset);",
        ),
        Some(&parent),
    );
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(child.color, acacia_core::Color::BLACK, "initial resets inherited color");
    assert_eq!(child.display, Display::Flex, "inherit copies non-inherited display");
    assert_eq!(
        child.padding.top,
        LengthPercentage::Px(0.0),
        "unset resets non-inherited padding-top to initial"
    );
    assert_eq!(child.font_weight, parent.font_weight, "unset inherits font-weight");

    // `revert` through `var()` restores the UA origin and tracks custom dependency.
    let (reverted, rev_diags) = run(
        "display: block; font-size: 32px;",
        concat!(
            "--rev: var(--undef, revert);",
            "display: inline; display: var(--rev);",
            "font-size: 10px; font-size: var(--rev);",
            "color: #0000ff; color: var(--rev);",
            "padding-top: 25px; padding-top: var(--rev);",
        ),
        Some(&parent),
    );
    assert!(rev_diags.is_empty(), "{rev_diags:?}");
    assert_eq!(reverted.display, Display::Block, "revert restores UA display");
    assert_eq!(reverted.font_size, 32.0, "revert restores UA font-size");
    assert_eq!(
        reverted.color, parent.color,
        "revert without UA rule inherits inherited color"
    );
    assert_eq!(
        reverted.padding.top,
        LengthPercentage::Px(0.0),
        "revert without UA rule resets non-inherited padding-top"
    );
    assert!(
        reverted.custom_dependencies.reads("--rev"),
        "reverted declaration still records its custom property dependency"
    );

    // `all` with CSS-wide keywords directly and through `var()` leaves `direction` and `unicode-bidi` intact.
    for kw in ["initial", "inherit", "unset", "revert"] {
        let direct_css =
            format!("direction: rtl; unicode-bidi: bidi-override; color: #00ff00; padding-top: 15px; all: {kw};");
        let (direct, direct_diags) = run("display: block;", &direct_css, Some(&parent));
        assert!(direct_diags.is_empty(), "all: {kw} diags: {direct_diags:?}");
        assert_eq!(direct.direction, Direction::Rtl, "all: {kw} preserves direction");
        assert_eq!(
            direct.unicode_bidi,
            UnicodeBidi::BidiOverride,
            "all: {kw} preserves unicode-bidi"
        );

        let via_var_css = format!(
            "--k: var(--undef, {kw}); direction: rtl; unicode-bidi: bidi-override; \
             color: #00ff00; padding-top: 15px; all: var(--k);"
        );
        let (via_var, var_diags) = run("display: block;", &via_var_css, Some(&parent));
        assert!(var_diags.is_empty(), "all: var(--k={kw}) diags: {var_diags:?}");
        assert_eq!(via_var.direction, Direction::Rtl, "all: var({kw}) preserves direction");
        assert_eq!(
            via_var.unicode_bidi,
            UnicodeBidi::BidiOverride,
            "all: var({kw}) preserves unicode-bidi"
        );
        assert_eq!(
            via_var.display, direct.display,
            "all: var({kw}) matches direct all: {kw}"
        );
        assert_eq!(via_var.color, direct.color, "all: var({kw}) matches direct all: {kw}");
        assert_eq!(
            via_var.padding.top, direct.padding.top,
            "all: var({kw}) matches direct all: {kw}"
        );
    }

    // Extra tokens beside a CSS-wide keyword after `var()` substitution are invalid.
    let (bad, bad_diags) = run(
        "",
        "--kw: var(--undef, inherit); color: var(--kw) #00ff00;",
        Some(&parent),
    );
    assert_eq!(bad_diags.len(), 1);
    assert_eq!(bad.color, parent.color, "IACVT falls back to unset/inherited");
}

#[test]
fn table_presentational_width_and_height_attributes_resolve_below_author_css() {
    use crate::LengthPercentageAuto;
    use crate::selector::DomAccess;
    use acacia_core::Entity;

    struct SingleEl<'a> {
        tag: &'a str,
        attrs: &'a [(&'a str, &'a str)],
    }

    impl DomAccess for SingleEl<'_> {
        fn tag(&self, _: Entity) -> &str {
            self.tag
        }
        fn id(&self, _: Entity) -> Option<&str> {
            None
        }
        fn classes(&self, _: Entity) -> &[String] {
            &[]
        }
        fn attribute(&self, _: Entity, name: &str) -> Option<&str> {
            self.attrs.iter().find(|(k, _)| *k == name).map(|(_, v)| *v)
        }
        fn pseudo_state(&self, _: Entity) -> crate::PseudoState {
            crate::PseudoState::empty()
        }
        fn parent_idx(&self, _: Entity) -> Option<Entity> {
            None
        }
        fn child_count(&self, _: Entity) -> usize {
            0
        }
        fn child_at(&self, _: Entity, _: usize) -> Option<Entity> {
            None
        }
        fn inline_declarations(&self, _: Entity) -> &[crate::specified::Declaration] {
            &[]
        }
    }

    let e = Entity::new(0, 1);
    let ctx = StyleContext::on(MediaEnvironment::default());

    let td_pct = SingleEl {
        tag: "td",
        attrs: &[("width", "0.5%"), ("height", "25")],
    };
    let (style, _) = StyleResolver::resolve_with_diagnostics(&td_pct, e, None, &[], ctx);
    assert_eq!(style.width, LengthPercentageAuto::Percent(0.5));
    assert_eq!(style.height, LengthPercentageAuto::Px(25.0));

    let td_zero = SingleEl {
        tag: "td",
        attrs: &[("width", "0"), ("height", "0%")],
    };
    let (zero_style, _) = StyleResolver::resolve_with_diagnostics(&td_zero, e, None, &[], ctx);
    assert_eq!(zero_style.width, LengthPercentageAuto::Auto);
    assert_eq!(zero_style.height, LengthPercentageAuto::Auto);

    let sheet = crate::parse_stylesheet("td { width: 120px; }").unwrap();
    let (override_style, _) = StyleResolver::resolve_with_diagnostics(&td_pct, e, None, &[sheet], ctx);
    assert_eq!(override_style.width, LengthPercentageAuto::Px(120.0));
}
