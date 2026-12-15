#[test]
fn parses_background_image_fitting_properties() {
    let css = ".x { background-size: contain; background-position: center; background-repeat: no-repeat; }";
    let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(css);

    assert!(diagnostics.is_empty(), "diagnostics: {diagnostics:?}");
    assert_eq!(
        *sheet.rules[0].declarations[0].parsed().unwrap(),
        CssProperty::BackgroundSize(vec![BackgroundSize::Contain])
    );
    assert_eq!(
        *sheet.rules[0].declarations[1].parsed().unwrap(),
        CssProperty::BackgroundPosition(vec![BackgroundPosition {
            x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
            y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
        }])
    );
    assert_eq!(
        *sheet.rules[0].declarations[2].parsed().unwrap(),
        CssProperty::BackgroundRepeat(vec![BackgroundRepeat {
            x: UIBackgroundRepeatStyle::NoRepeat,
            y: UIBackgroundRepeatStyle::NoRepeat,
        }])
    );
}

#[test]
fn parses_explicit_background_sizes() {
    for (value, expected) in [
        (
            "auto",
            BackgroundSize::Explicit {
                width: BackgroundSizeValue::Auto,
                height: BackgroundSizeValue::Auto,
            },
        ),
        (
            "24px",
            BackgroundSize::Explicit {
                width: BackgroundSizeValue::Length(LengthPercentage::Px(24.0)),
                height: BackgroundSizeValue::Auto,
            },
        ),
        (
            "50% 25%",
            BackgroundSize::Explicit {
                width: BackgroundSizeValue::Length(LengthPercentage::Percent(50.0)),
                height: BackgroundSizeValue::Length(LengthPercentage::Percent(25.0)),
            },
        ),
        ("cover", BackgroundSize::Cover),
    ] {
        assert_eq!(
            inline_longhand("background-size", value),
            CssProperty::BackgroundSize(vec![expected])
        );
    }
}

#[test]
fn parses_background_position_axes_and_edge_offsets() {
    for (value, expected) in [
        (
            "right bottom",
            BackgroundPosition {
                x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(100.0)),
                y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(100.0)),
            },
        ),
        (
            "top left",
            BackgroundPosition {
                x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0)),
                y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0)),
            },
        ),
        (
            "25% 12px",
            BackgroundPosition {
                x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(25.0)),
                y: BackgroundPositionAxis::Offset(LengthPercentage::Px(12.0)),
            },
        ),
        (
            "right 10px bottom 20%",
            BackgroundPosition {
                x: BackgroundPositionAxis::End(LengthPercentage::Px(10.0)),
                y: BackgroundPositionAxis::End(LengthPercentage::Percent(20.0)),
            },
        ),
        (
            "bottom 20% right 10px",
            BackgroundPosition {
                x: BackgroundPositionAxis::End(LengthPercentage::Px(10.0)),
                y: BackgroundPositionAxis::End(LengthPercentage::Percent(20.0)),
            },
        ),
        (
            "center left",
            BackgroundPosition {
                x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0)),
                y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
            },
        ),
        (
            "right 10px center",
            BackgroundPosition {
                x: BackgroundPositionAxis::End(LengthPercentage::Px(10.0)),
                y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
            },
        ),
        (
            "center bottom 8px",
            BackgroundPosition {
                x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
                y: BackgroundPositionAxis::End(LengthPercentage::Px(8.0)),
            },
        ),
        (
            "top 12px left",
            BackgroundPosition {
                x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0)),
                y: BackgroundPositionAxis::Start(LengthPercentage::Px(12.0)),
            },
        ),
        (
            "bottom right 4px",
            BackgroundPosition {
                x: BackgroundPositionAxis::End(LengthPercentage::Px(4.0)),
                y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(100.0)),
            },
        ),
    ] {
        assert_eq!(
            inline_longhand("background-position", value),
            CssProperty::BackgroundPosition(vec![expected]),
            "value: {value}"
        );
    }
}

#[test]
fn parses_background_repeat_axis_forms() {
    for (value, expected) in [
        (
            "repeat-x",
            BackgroundRepeat {
                x: UIBackgroundRepeatStyle::Repeat,
                y: UIBackgroundRepeatStyle::NoRepeat,
            },
        ),
        (
            "repeat-y",
            BackgroundRepeat {
                x: UIBackgroundRepeatStyle::NoRepeat,
                y: UIBackgroundRepeatStyle::Repeat,
            },
        ),
        (
            "space round",
            BackgroundRepeat {
                x: UIBackgroundRepeatStyle::Space,
                y: UIBackgroundRepeatStyle::Round,
            },
        ),
    ] {
        assert_eq!(
            inline_longhand("background-repeat", value),
            CssProperty::BackgroundRepeat(vec![expected])
        );
    }

    let important = parse_stylesheet(".x { background-repeat: no-repeat !important; }").unwrap();
    assert!(important.rules[0].declarations[0].important);
}

#[test]
fn parses_comma_separated_background_layer_lists() {
    assert_eq!(
        inline_longhand("background-size", "cover, 12px 24px, contain"),
        CssProperty::BackgroundSize(vec![
            BackgroundSize::Cover,
            BackgroundSize::Explicit {
                width: BackgroundSizeValue::Length(LengthPercentage::Px(12.0)),
                height: BackgroundSizeValue::Length(LengthPercentage::Px(24.0)),
            },
            BackgroundSize::Contain,
        ])
    );
    assert_eq!(
        inline_longhand("background-position", "left top, center, right 4px bottom 8px"),
        CssProperty::BackgroundPosition(vec![
            BackgroundPosition {
                x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0)),
                y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0)),
            },
            BackgroundPosition::CENTER,
            BackgroundPosition {
                x: BackgroundPositionAxis::End(LengthPercentage::Px(4.0)),
                y: BackgroundPositionAxis::End(LengthPercentage::Px(8.0)),
            },
        ])
    );
    assert_eq!(
        inline_longhand("background-repeat", "no-repeat, repeat-x, space round"),
        CssProperty::BackgroundRepeat(vec![
            BackgroundRepeat {
                x: UIBackgroundRepeatStyle::NoRepeat,
                y: UIBackgroundRepeatStyle::NoRepeat,
            },
            BackgroundRepeat {
                x: UIBackgroundRepeatStyle::Repeat,
                y: UIBackgroundRepeatStyle::NoRepeat,
            },
            BackgroundRepeat {
                x: UIBackgroundRepeatStyle::Space,
                y: UIBackgroundRepeatStyle::Round,
            },
        ])
    );
    assert_eq!(
        inline_longhand("background-origin", "border-box, padding-box, content-box"),
        CssProperty::BackgroundOrigin(vec![
            BackgroundBox::BorderBox,
            BackgroundBox::PaddingBox,
            BackgroundBox::ContentBox,
        ])
    );
    assert_eq!(
        inline_longhand("background-clip", "content-box, border-box"),
        CssProperty::BackgroundClip(vec![BackgroundBox::ContentBox, BackgroundBox::BorderBox])
    );
}

#[test]
fn rejects_background_values_without_supported_semantics() {
    for css in [
        ".x { background-size: -1px; }",
        ".x { background-size: 10bogus; }",
        ".x { background-repeat: repeat banana; }",
        ".x { background-position: left right top; }",
        ".x { background-position: top 10px; }",
        ".x { background-position: bottom 20%; }",
        ".x { background-position: 10px left; }",
        ".x { background-position: 20% right; }",
        ".x { background-position: left right; }",
        ".x { background-position: top bottom; }",
        ".x { background-position: left 10px 20px; }",
        ".x { background-position: top 10px 20px; }",
        ".x { background-position: 10px bottom 20px; }",
        ".x { background-position: center 10px top; }",
        ".x { background-position: center 10px top 20px; }",
        ".x { background-position: 10px 20px 30px; }",
        ".x { background-position: left 10px right 20px; }",
        ".x { object-position: top 10px; }",
        ".x { mask-position: 10px left; }",
    ] {
        let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(css);
        assert!(sheet.rules[0].declarations.is_empty(), "css: {css}");
        assert_eq!(diagnostics.len(), 1, "css: {css}");
        assert_eq!(
            diagnostics[0].reason,
            CssDropReason::UnsupportedValue,
            "css: {css}"
        );
    }
}

#[test]
fn only_the_background_keeps_the_three_value_position() {
    let three = BackgroundPosition {
        x: BackgroundPositionAxis::End(LengthPercentage::Px(10.0)),
        y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
    };
    assert_eq!(
        inline_longhand("background-position", "right 10px center"),
        CssProperty::BackgroundPosition(vec![three])
    );
    assert!(
        properties(".x { background: url(\"bg.png\") right 10px center; }")
            .contains(&CssProperty::BackgroundPosition(vec![three]))
    );

    let four = BackgroundPosition {
        x: BackgroundPositionAxis::End(LengthPercentage::Px(10.0)),
        y: BackgroundPositionAxis::Start(LengthPercentage::Px(4.0)),
    };
    assert_eq!(
        inline_longhand("object-position", "right 10px top 4px"),
        CssProperty::ObjectPosition(four)
    );
    assert_eq!(
        inline_longhand("mask-position", "top 4px right 10px"),
        CssProperty::MaskPosition(four)
    );
    assert!(
        properties(".x { mask: url(\"m.png\") right 10px top 4px; }").contains(&CssProperty::MaskPosition(four))
    );

    // `<position>` (CSS Values 4 § 8.3) has no three-value form.
    for css in [
        ".x { object-position: right 10px center; }",
        ".x { object-position: left top 10px; }",
        ".x { mask-position: center bottom 8px; }",
        ".x { mask-position: top 12px left; }",
        ".x { mask: url(\"m.png\") right 10px center; }",
        ".x { background-image: radial-gradient(at right 10px center, red, blue); }",
        ".x { background-image: conic-gradient(at center bottom 8px, red, blue); }",
        ".x { clip-path: circle(10px at right 10px center); }",
        ".x { clip-path: ellipse(10px 20px at top 12px left); }",
    ] {
        assert!(properties(css).is_empty(), "css: {css}");
    }
}

#[test]
fn checked_and_disabled_pseudo_classes_are_supported_selectors() {
    // These parse cleanly and produce a rule with no diagnostics.
    for css in [
        ".toggle:checked { background-color: red; }",
        "input:disabled { opacity: 0.5; }",
    ] {
        let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
        assert_eq!(sheet.rules.len(), 1, "rule should survive for {css:?}");
        assert!(
            diags.is_empty(),
            "no diagnostics for {css:?}, got {diags:?}"
        );
    }
}

/// The track list an implicit-track declaration parses into.
fn auto_tracks(css: &str) -> Vec<TrackSize> {
    match single_property(css) {
        CssProperty::GridAutoColumns(tracks) | CssProperty::GridAutoRows(tracks) => tracks,
        other => panic!("expected an implicit track list, got {other:?}"),
    }
}

#[test]
fn parses_the_track_list_a_grid_sizes_its_implicit_tracks_with() {
    assert_eq!(
        auto_tracks(".x { grid-auto-columns: auto; }"),
        vec![TrackSize::single(TrackBreadth::Auto)]
    );
    assert_eq!(
        auto_tracks(".x { grid-auto-rows: 40px min-content 2fr; }"),
        vec![
            TrackSize::single(TrackBreadth::Px(40.0)),
            TrackSize::single(TrackBreadth::MinContent),
            TrackSize::single(TrackBreadth::Fr(2.0)),
        ]
    );
    assert_eq!(
        auto_tracks(".x { grid-auto-columns: 25% max-content; }"),
        vec![
            TrackSize::single(TrackBreadth::Percent(25.0)),
            TrackSize::single(TrackBreadth::MaxContent)
        ]
    );
}

#[test]
fn an_implicit_track_list_has_no_none_and_is_never_empty() {
    // `none` says a box has no explicit tracks, which is a statement only
    // `grid-template-*` can make. There is no equivalent for the tracks a grid
    // creates on demand: accepting one would leave an empty list and no size to
    // give an item placed outside the template.
    for value in ["none", "10", "sideways", "40px none"] {
        let css = format!(".x {{ grid-auto-rows: {value}; }}");
        let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(&css);
        assert!(
            sheet.rules[0].declarations.is_empty(),
            "`grid-auto-rows: {value}` must be refused"
        );
        assert!(
            !diagnostics.is_empty(),
            "`grid-auto-rows: {value}` must say why"
        );
    }

    assert_eq!(
        single_property(".x { grid-template-rows: none; }"),
        CssProperty::GridTemplateRows(Vec::new()),
        "`none` stays a value the template grammar takes"
    );
}

/// The flow a grid places its automatic items with. `dense` names the packing
/// alone, so it carries the initial `row` axis with it.
#[test]
fn parses_every_grid_auto_flow_the_engine_implements() {
    for (value, expected) in [
        ("row", GridAutoFlow::Row),
        ("column", GridAutoFlow::Column),
        ("dense", GridAutoFlow::RowDense),
        ("row dense", GridAutoFlow::RowDense),
        ("column dense", GridAutoFlow::ColumnDense),
    ] {
        assert_eq!(
            single_property(&format!(".x {{ grid-auto-flow: {value}; }}")),
            CssProperty::GridAutoFlow(expected),
            "`grid-auto-flow: {value}`"
        );
    }
}

#[test]
fn a_grid_auto_flow_the_engine_does_not_implement_is_refused() {
    // The engine's flows are exactly the five spellings above. Anything else,
    // including CSS orderings this grid does not implement, is refused with a
    // diagnostic rather than stored as some nearby flow.
    for value in ["dense row", "row column", "sparse", "dense dense", "1"] {
        let css = format!(".x {{ grid-auto-flow: {value}; }}");
        let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(&css);
        assert!(
            sheet.rules[0].declarations.is_empty(),
            "`grid-auto-flow: {value}` must be refused"
        );
        assert!(
            !diagnostics.is_empty(),
            "`grid-auto-flow: {value}` must say why"
        );
    }
}

/// The gestures an element permits. Every spelling the row publishes parses,
/// and each one names its own permissions.
#[test]
fn parses_every_touch_action_the_engine_implements() {
    for (value, expected) in [
        ("auto", TouchAction::Auto),
        ("none", TouchAction::None),
        ("manipulation", TouchAction::Manipulation),
        ("pan-x", TouchAction::PanX),
        ("pan-y", TouchAction::PanY),
        ("pinch-zoom", TouchAction::PinchZoom),
        ("pan-x pan-y", TouchAction::PanXPanY),
        ("pan-y pan-x", TouchAction::PanXPanY),
        ("pan-x pinch-zoom", TouchAction::PanXPinchZoom),
        ("pinch-zoom pan-x", TouchAction::PanXPinchZoom),
        ("pan-y pinch-zoom", TouchAction::PanYPinchZoom),
        ("pinch-zoom pan-y", TouchAction::PanYPinchZoom),
        ("pan-x pan-y pinch-zoom", TouchAction::PanXPanYPinchZoom),
        ("pinch-zoom pan-y pan-x", TouchAction::PanXPanYPinchZoom),
    ] {
        assert_eq!(
            single_property(&format!(".x {{ touch-action: {value}; }}")),
            CssProperty::TouchAction(expected),
            "`touch-action: {value}`"
        );
    }
}

#[test]
fn a_touch_action_the_engine_does_not_implement_is_refused() {
    for value in [
        "pan-x pan-x",
        "pan-y pan-y",
        "pinch-zoom pinch-zoom",
        "pan-y pan-x pan-y",
        "auto none",
        "manipulation pinch-zoom",
        "pan-left",
        "1",
    ] {
        let css = format!(".x {{ touch-action: {value}; }}");
        let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(&css);
        assert!(
            sheet.rules[0].declarations.is_empty(),
            "`touch-action: {value}` must be refused"
        );
        assert!(
            !diagnostics.is_empty(),
            "`touch-action: {value}` must say why"
        );
    }
}

/// What a value permits is read off the value itself. `auto` and
/// `manipulation` permit every gesture this engine recognizes.
#[test]
fn a_touch_action_states_the_gestures_it_permits() {
    for (value, pan_x, pan_y, pinch) in [
        (TouchAction::Auto, true, true, true),
        (TouchAction::Manipulation, true, true, true),
        (TouchAction::None, false, false, false),
        (TouchAction::PanX, true, false, false),
        (TouchAction::PanY, false, true, false),
        (TouchAction::PinchZoom, false, false, true),
        (TouchAction::PanXPanY, true, true, false),
        (TouchAction::PanXPinchZoom, true, false, true),
        (TouchAction::PanYPinchZoom, false, true, true),
        (TouchAction::PanXPanYPinchZoom, true, true, true),
    ] {
        let permissions = value.permissions();
        assert_eq!(permissions.pan_x(), pan_x, "{value:?} horizontal panning");
        assert_eq!(permissions.pan_y(), pan_y, "{value:?} vertical panning");
        assert_eq!(permissions.pinch(), pinch, "{value:?} pinching");
    }
}

/// Nested policies compose by intersection: a gesture survives only where
/// every value along the chain permits it.
#[test]
fn touch_action_permissions_intersect() {
    let pan_x_only = TouchAction::PanX.permissions();
    let pan_y_pinch = TouchAction::PanYPinchZoom.permissions();
    assert_eq!(
        pan_x_only.intersect(pan_y_pinch),
        TouchActionPermissions::NONE,
        "policies that share no gesture permit none"
    );
    assert_eq!(
        TouchActionPermissions::ALL.intersect(pan_x_only),
        pan_x_only,
        "an unrestricted ancestor keeps what its descendant permits"
    );
    assert_eq!(
        TouchAction::PanXPanY
            .permissions()
            .intersect(TouchAction::PanXPinchZoom.permissions()),
        TouchAction::PanX.permissions(),
        "only the gestures both permit survive"
    );
}

#[test]
fn parses_the_lines_a_grid_item_is_placed_between() {
    for (value, expected) in [
        (
            "auto",
            GridPlacementSpec {
                start: GridEdge::Auto,
                end: GridEdge::Auto,
            },
        ),
        (
            "3",
            GridPlacementSpec {
                start: GridEdge::Line(3),
                end: GridEdge::Auto,
            },
        ),
        (
            "-2",
            GridPlacementSpec {
                start: GridEdge::Line(-2),
                end: GridEdge::Auto,
            },
        ),
        (
            "2 / 4",
            GridPlacementSpec {
                start: GridEdge::Line(2),
                end: GridEdge::Line(4),
            },
        ),
        (
            "auto / 4",
            GridPlacementSpec {
                start: GridEdge::Auto,
                end: GridEdge::Line(4),
            },
        ),
        (
            "2 / auto",
            GridPlacementSpec {
                start: GridEdge::Line(2),
                end: GridEdge::Auto,
            },
        ),
        (
            "span 2",
            GridPlacementSpec {
                start: GridEdge::Span(2),
                end: GridEdge::Auto,
            },
        ),
        (
            "first / span 3 col",
            GridPlacementSpec {
                start: GridEdge::Named(String::from("first")),
                end: GridEdge::NamedSpan {
                    count: 3,
                    name: String::from("col"),
                },
            },
        ),
        (
            "2 header",
            GridPlacementSpec {
                start: GridEdge::NamedLine {
                    index: 2,
                    name: String::from("header"),
                },
                end: GridEdge::Auto,
            },
        ),
    ] {
        let sheet = parse_stylesheet(&format!(".x {{ grid-column: {value}; }}")).unwrap();
        let props: Vec<CssProperty> = sheet.rules[0]
            .declarations
            .iter()
            .filter_map(|decl| decl.parsed().cloned())
            .collect();
        assert_eq!(
            props,
            vec![
                CssProperty::GridColumnStart(expected.start.clone()),
                CssProperty::GridColumnEnd(expected.end.clone()),
            ],
            "`grid-column: {value}`"
        );
    }

    assert_eq!(
        single_property(".x { grid-row-start: 2; }"),
        CssProperty::GridRowStart(GridEdge::Line(2))
    );
    assert_eq!(
        single_property(".x { grid-row-end: span 3; }"),
        CssProperty::GridRowEnd(GridEdge::Span(3))
    );
    assert_eq!(
        single_property(".x { grid-column-start: named; }"),
        CssProperty::GridColumnStart(GridEdge::Named(String::from("named")))
    );
    assert_eq!(
        single_property(".x { grid-column-end: auto; }"),
        CssProperty::GridColumnEnd(GridEdge::Auto)
    );
}

#[test]
fn a_grid_line_that_names_no_line_is_refused() {
    for value in ["0", "1.5", "2 / 0", "span 0", "span -1", "span"] {
        let css = format!(".x {{ grid-row: {value}; }}");
        let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(&css);
        assert!(
            sheet.rules[0].declarations.is_empty(),
            "`grid-row: {value}` must be refused"
        );
        assert!(!diagnostics.is_empty(), "`grid-row: {value}` must say why");
    }
}

#[test]
fn parses_grid_template_areas_and_line_names() {
    assert_eq!(
        single_property(r#".x { grid-template-areas: "header header" "nav main" ". footer"; }"#),
        CssProperty::GridTemplateAreas(GridTemplateAreas(vec![
            vec![Some(String::from("header")), Some(String::from("header"))],
            vec![Some(String::from("nav")), Some(String::from("main"))],
            vec![None, Some(String::from("footer"))],
        ]))
    );
    // Non-rectangular / ragged area matrices are invalid.
    for bad in [
        r#".x { grid-template-areas: "a a" "a b"; }"#,
        r#".x { grid-template-areas: "a . a"; }"#,
        r#".x { grid-template-areas: "a a" "b"; }"#,
    ] {
        let (sheet, _) = parse_stylesheet_with_diagnostics(bad);
        assert!(sheet.rules[0].declarations.is_empty(), "{bad} must be refused");
    }
    assert_eq!(
        single_property(".x { grid-template-columns: [start] 100px [mid] 1fr [end]; }"),
        CssProperty::GridTemplateColumns(vec![
            TrackComponent::LineNames(vec![String::from("start")]),
            TrackComponent::Single(TrackSize::single(TrackBreadth::Px(100.0))),
            TrackComponent::LineNames(vec![String::from("mid")]),
            TrackComponent::Single(TrackSize::single(TrackBreadth::Fr(1.0))),
            TrackComponent::LineNames(vec![String::from("end")]),
        ])
    );
}

fn picture(url: &str, hotspot: Option<[f32; 2]>, fallback: Cursor) -> Cursor {
    Cursor::Image(CursorImage {
        url: url.to_owned(),
        hotspot,
        fallback: Box::new(fallback),
    })
}

/// A picture is named the way any image is, by a catalog key in `url()`,
/// with an optional hotspot and the shape to fall back on.
#[test]
fn parses_a_cursor_picture_with_its_fallback() {
    for (value, expected) in [
        (
            "url(cursor.png), pointer",
            picture("cursor.png", None, Cursor::Pointer),
        ),
        (
            "url(\"cursor.png\") 4 4, pointer",
            picture("cursor.png", Some([4.0, 4.0]), Cursor::Pointer),
        ),
        (
            "url('hand.png') 0 2.5, none",
            picture("hand.png", Some([0.0, 2.5]), Cursor::CursorNone),
        ),
    ] {
        assert_eq!(
            single_property(&format!(".x {{ cursor: {value}; }}")),
            CssProperty::Cursor(expected),
            "`cursor: {value}`"
        );
    }
}

#[test]
fn a_cursor_picture_the_window_could_not_try_is_refused() {
    // One picture, one hotspot of two non-negative numbers, and a keyword
    // after the comma: anything else is dropped with a diagnostic rather than
    // read as some nearby cursor the author did not write.
    for value in [
        "url(cursor.png)",
        "url(cursor.png) 4 4",
        "url(cursor.png) 4 4 pointer",
        "url(cursor.png) 4, pointer",
        "url(cursor.png) -1 2, pointer",
        "url(cursor.png) 4 4 4, pointer",
        "url(cursor.png) 4px 4px, pointer",
        "url(a.png), url(b.png), pointer",
        "url(cursor.png), url(cursor.png)",
        "url(cursor.png), sideways",
        "url(cursor.png), pointer default",
        "\"cursor.png\", pointer",
        "pointer, url(cursor.png)",
        "pointer default",
    ] {
        let css = format!(".x {{ cursor: {value}; }}");
        let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(&css);
        assert!(
            sheet.rules[0].declarations.is_empty(),
            "`cursor: {value}` must be refused"
        );
        assert!(!diagnostics.is_empty(), "`cursor: {value}` must say why");
    }
}

#[test]
fn material_accepts_asset_scheme_url_and_rejects_asset_function() {
    let id = acacia_core::AssetId::from_stable_name("materials/hero.mat");
    let material = crate::descriptor_by_name("-acacia-material").unwrap();

    let from_url = material.parse_value(&format!("url(\"asset:{id}\")")).unwrap();
    assert_eq!(from_url, crate::CssProperty::Material(crate::MaterialSource::Asset(id)));
    assert_eq!(from_url.format_css(), format!("url(\"asset:{id}\")"));

    let from_string = material.parse_value(&format!("\"asset:{id}\"")).unwrap();
    assert_eq!(
        from_string,
        crate::CssProperty::Material(crate::MaterialSource::Asset(id))
    );

    let from_project_url = material.parse_value("url(\"project://materials/hero.mat\")").unwrap();
    assert_eq!(
        from_project_url,
        crate::CssProperty::Material(crate::MaterialSource::Url("project://materials/hero.mat".to_owned()))
    );

    assert_eq!(
        material.parse_value("\"\"").unwrap(),
        crate::CssProperty::Material(crate::MaterialSource::None)
    );
    assert!(material.parse_value(&format!("asset(\"{id}\")")).is_err());
    assert!(material.parse_value("url(\"asset:not-a-uuid\")").is_err());
}

#[test]
fn parses_anchor_positioning_and_interest_delay_properties() {
    assert_eq!(
        inline_longhand("anchor-name", "none"),
        CssProperty::AnchorName(AnchorName(Vec::new()))
    );
    assert_eq!(
        inline_longhand("anchor-name", "--tip, --other"),
        CssProperty::AnchorName(AnchorName(vec!["--tip".into(), "--other".into()]))
    );
    assert_eq!(
        inline_longhand("position-anchor", "auto"),
        CssProperty::PositionAnchor(PositionAnchor::Auto)
    );
    assert_eq!(
        inline_longhand("position-anchor", "none"),
        CssProperty::PositionAnchor(PositionAnchor::None)
    );
    assert_eq!(
        inline_longhand("position-anchor", "--tip"),
        CssProperty::PositionAnchor(PositionAnchor::Name("--tip".into()))
    );
    for (value, side, alignment) in [
        ("top", PositionSide::Top, PositionAlignment::Center),
        ("top center", PositionSide::Top, PositionAlignment::Center),
        ("top span-left", PositionSide::Top, PositionAlignment::End),
        ("top span-right", PositionSide::Top, PositionAlignment::Start),
        ("bottom", PositionSide::Bottom, PositionAlignment::Center),
        ("bottom span-right", PositionSide::Bottom, PositionAlignment::Start),
        ("bottom span-left", PositionSide::Bottom, PositionAlignment::End),
        ("left", PositionSide::Left, PositionAlignment::Center),
        ("left span-top", PositionSide::Left, PositionAlignment::End),
        ("left span-bottom", PositionSide::Left, PositionAlignment::Start),
        ("right", PositionSide::Right, PositionAlignment::Center),
        ("right span-top", PositionSide::Right, PositionAlignment::End),
        ("right span-bottom", PositionSide::Right, PositionAlignment::Start),
    ] {
        assert_eq!(
            inline_longhand("position-area", value),
            CssProperty::PositionArea(PositionArea::Area { side, alignment }),
            "position-area: {value}"
        );
    }
    assert_eq!(
        inline_longhand("position-area", "none"),
        CssProperty::PositionArea(PositionArea::None)
    );
    assert_eq!(
        inline_longhand("position-try-fallbacks", "none"),
        CssProperty::PositionTryFallbacks(PositionTryFallbacks::NONE)
    );
    assert_eq!(
        inline_longhand("position-try-fallbacks", "flip-block"),
        CssProperty::PositionTryFallbacks(PositionTryFallbacks {
            flip_block: true,
            flip_inline: false,
        })
    );
    assert_eq!(
        inline_longhand("position-try-fallbacks", "flip-inline flip-block"),
        CssProperty::PositionTryFallbacks(PositionTryFallbacks {
            flip_block: true,
            flip_inline: true,
        })
    );
    assert_eq!(
        inline_longhand("interest-delay-start", "normal"),
        CssProperty::InterestDelayStart(InterestDelay::Normal)
    );
    assert_eq!(
        inline_longhand("interest-delay-end", "250ms"),
        CssProperty::InterestDelayEnd(InterestDelay::Seconds(0.25))
    );
    assert_eq!(
        inline_longhand("interest-delay-start", "0s"),
        CssProperty::InterestDelayStart(InterestDelay::Seconds(0.0))
    );
    for (prop, ctor) in [
        ("nav-up", CssProperty::NavUp as fn(NavTarget) -> CssProperty),
        ("nav-right", CssProperty::NavRight as fn(NavTarget) -> CssProperty),
        ("nav-down", CssProperty::NavDown as fn(NavTarget) -> CssProperty),
        ("nav-left", CssProperty::NavLeft as fn(NavTarget) -> CssProperty),
    ] {
        assert_eq!(inline_longhand(prop, "auto"), ctor(NavTarget::Auto));
        assert_eq!(inline_longhand(prop, "#target"), ctor(NavTarget::Id("#target".into())));
        assert_eq!(ctor(NavTarget::Auto).format_css(), "auto");
        assert_eq!(ctor(NavTarget::Id("#target".into())).format_css(), "#target");
    }
}

#[test]
fn rejects_invalid_anchor_positioning_and_interest_delay_values() {
    for (prop, value) in [
        ("anchor-name", "card"),
        ("anchor-name", "--"),
        ("anchor-name", "--a --b"),
        ("position-anchor", "card"),
        ("position-anchor", "--"),
        ("position-area", "center"),
        ("position-area", "span-all"),
        ("position-area", "top span-top"),
        ("position-area", "bottom span-bottom"),
        ("position-area", "left span-left"),
        ("position-area", "right span-right"),
        ("position-area", "top left"),
        ("position-try-fallbacks", "flip-start"),
        ("position-try-fallbacks", "flip-block flip-block"),
        ("position-try-fallbacks", "flip-inline flip-inline"),
        ("position-try-fallbacks", "none flip-block"),
        ("interest-delay-start", "-100ms"),
        ("interest-delay-end", "auto"),
        ("nav-up", "target"),
        ("nav-right", "#123"),
        ("nav-down", "10px"),
        ("nav-left", "#a #b"),
    ] {
        let css = format!(".x {{ {prop}: {value}; }}");
        let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(&css);
        assert!(
            sheet.rules[0].declarations.is_empty(),
            "`{prop}: {value}` must be refused"
        );
        assert!(!diagnostics.is_empty(), "`{prop}: {value}` must emit diagnostic");
    }
    assert_eq!(inline_longhand("position-anchor", "none").format_css(), "none");
}
