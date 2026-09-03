#[test]
fn parses_background_image_fitting_properties() {
    let css = ".x { background-size: contain; background-position: center; background-repeat: no-repeat; }";
    let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(css);

    assert!(diagnostics.is_empty(), "diagnostics: {diagnostics:?}");
    assert_eq!(
        *sheet.rules[0].declarations[0].parsed().unwrap(),
        CssProperty::BackgroundSize(BackgroundSize::Contain)
    );
    assert_eq!(
        *sheet.rules[0].declarations[1].parsed().unwrap(),
        CssProperty::BackgroundPosition(BackgroundPosition {
            x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
            y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
        })
    );
    assert_eq!(
        *sheet.rules[0].declarations[2].parsed().unwrap(),
        CssProperty::BackgroundRepeat(BackgroundRepeat {
            x: BackgroundRepeatStyle::NoRepeat,
            y: BackgroundRepeatStyle::NoRepeat,
        })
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
            CssProperty::BackgroundSize(expected)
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
    ] {
        assert_eq!(
            inline_longhand("background-position", value),
            CssProperty::BackgroundPosition(expected),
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
                x: BackgroundRepeatStyle::Repeat,
                y: BackgroundRepeatStyle::NoRepeat,
            },
        ),
        (
            "repeat-y",
            BackgroundRepeat {
                x: BackgroundRepeatStyle::NoRepeat,
                y: BackgroundRepeatStyle::Repeat,
            },
        ),
        (
            "space round",
            BackgroundRepeat {
                x: BackgroundRepeatStyle::Space,
                y: BackgroundRepeatStyle::Round,
            },
        ),
    ] {
        assert_eq!(
            inline_longhand("background-repeat", value),
            CssProperty::BackgroundRepeat(expected)
        );
    }

    let important = parse_stylesheet(".x { background-repeat: no-repeat !important; }").unwrap();
    assert!(important.rules[0].declarations[0].important);
}

#[test]
fn rejects_background_values_without_supported_semantics() {
    for css in [
        ".x { background-size: -1px; }",
        ".x { background-size: 10q; }",
        ".x { background-repeat: repeat banana; }",
        ".x { background-position: left right top; }",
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
        vec![TrackSize::Auto]
    );
    assert_eq!(
        auto_tracks(".x { grid-auto-rows: 40px min-content 2fr; }"),
        vec![
            TrackSize::Px(40.0),
            TrackSize::MinContent,
            TrackSize::Fr(2.0),
        ]
    );
    assert_eq!(
        auto_tracks(".x { grid-auto-columns: 25% max-content; }"),
        vec![TrackSize::Percent(25.0), TrackSize::MaxContent]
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

#[test]
fn a_transition_duration_is_read_in_seconds_whichever_unit_it_was_written_in() {
    for (value, expected) in [
        ("opacity 0.25s", 0.25),
        ("opacity 250ms", 0.25),
        ("opacity 0s", 0.0),
        ("opacity calc(125ms * 2)", 0.25),
        ("opacity min(1s, 250ms) ease-in", 0.25),
    ] {
        let property = single_property(&format!(".x {{ transition: {value}; }}"));
        let CssProperty::Transition(ref transitions) = property else {
            panic!("`transition: {value}` parsed into {property:?}");
        };
        assert_eq!(transitions.len(), 1, "value: {value}");
        assert_eq!(transitions[0].duration_secs, expected, "value: {value}");
    }
}

#[test]
fn a_transition_whose_duration_has_no_reading_says_nothing_at_all() {
    for css in [
        ".x { transition: opacity -1s; }",
        ".x { transition: opacity 1e39s; }",
        ".x { transition: opacity 250; }",
        ".x { transition: opacity 250px; }",
        ".x { transition: opacity 1s, color -1s; }",
    ] {
        let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(css);
        assert!(
            sheet.rules[0].declarations.is_empty(),
            "one entry with no reading drops the whole list: {css}"
        );
        assert_eq!(diagnostics.len(), 1, "css: {css}");
    }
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
        ("pan-x pinch-zoom", TouchAction::PanXPinchZoom),
        ("pan-y pinch-zoom", TouchAction::PanYPinchZoom),
        ("pan-x pan-y pinch-zoom", TouchAction::PanXPanYPinchZoom),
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
    // The combinations are written in one order, so a rearranged or repeated
    // spelling is refused with a diagnostic rather than normalized into the
    // permissions it happens to name.
    for value in [
        "pan-y pan-x",
        "pinch-zoom pan-x",
        "pan-x pan-x",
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

/// A grid line is `auto` or a numbered line. Omitting the second line leaves
/// the end edge automatic, which is CSS's one-track-from-the-start rule.
#[test]
fn parses_the_lines_a_grid_item_is_placed_between() {
    for (value, expected) in [
        (
            "auto",
            GridLine {
                start: None,
                end: None,
            },
        ),
        (
            "3",
            GridLine {
                start: Some(3),
                end: None,
            },
        ),
        (
            "-2",
            GridLine {
                start: Some(-2),
                end: None,
            },
        ),
        (
            "2 / 4",
            GridLine {
                start: Some(2),
                end: Some(4),
            },
        ),
        (
            "auto / 4",
            GridLine {
                start: None,
                end: Some(4),
            },
        ),
        (
            "2 / auto",
            GridLine {
                start: Some(2),
                end: None,
            },
        ),
    ] {
        assert_eq!(
            single_property(&format!(".x {{ grid-column: {value}; }}")),
            CssProperty::GridColumn(expected),
            "`grid-column: {value}`"
        );
    }
}

#[test]
fn a_grid_line_that_names_no_line_is_refused() {
    // Lines are numbered from 1 at the start of the explicit grid and -1 at its
    // end, so there is no line 0 and no line between two of them: rounding one
    // into the nearest line would place a box where nobody asked for it.
    for value in ["0", "1.5", "2 / 0", "span 2", "first"] {
        let css = format!(".x {{ grid-row: {value}; }}");
        let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(&css);
        assert!(
            sheet.rules[0].declarations.is_empty(),
            "`grid-row: {value}` must be refused"
        );
        assert!(!diagnostics.is_empty(), "`grid-row: {value}` must say why");
    }
}
