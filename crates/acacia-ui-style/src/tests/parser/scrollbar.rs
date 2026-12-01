// What the engine's `scrollbar-*` look accepts: `auto` or a pixel length, and
// `auto` or a colour.

#[test]
fn a_scrollbar_length_is_auto_or_pixels() {
    assert!(matches!(
        single_property(".x { scrollbar-size: 14px; }"),
        CssProperty::ScrollbarSize(ScrollbarLength::Px(px)) if px == 14.0
    ));
    assert!(matches!(
        single_property(".x { scrollbar-thumb-size: auto; }"),
        CssProperty::ScrollbarThumbSize(ScrollbarLength::Auto)
    ));
    assert!(matches!(
        single_property(".x { scrollbar-track-inset: 0; }"),
        CssProperty::ScrollbarTrackInset(ScrollbarLength::Px(px)) if px == 0.0
    ));
}

/// A bar is no box, so a percentage has nothing to resolve against, and a
/// negative depth draws nothing anyone could take hold of.
#[test]
fn a_scrollbar_length_refuses_percentages_and_negative_lengths() {
    for css in [
        ".x { scrollbar-size: 50%; }",
        ".x { scrollbar-radius: -1px; }",
    ] {
        assert!(properties(css).is_empty(), "{css} must be refused");
    }
}

#[test]
fn a_scrollbar_colour_is_auto_or_a_colour() {
    assert!(matches!(
        single_property(".x { scrollbar-thumb-color: #ffffff14; }"),
        CssProperty::ScrollbarThumbColor(ScrollbarColor::Color(c))
            if (c.r - 1.0).abs() < 1e-6 && (c.a - 20.0 / 255.0).abs() < 1e-3
    ));
    assert!(matches!(
        single_property(".x { scrollbar-track-color: transparent; }"),
        CssProperty::ScrollbarTrackColor(ScrollbarColor::Color(c)) if c.a == 0.0
    ));
    assert!(matches!(
        single_property(".x { scrollbar-hover-track-color: auto; }"),
        CssProperty::ScrollbarHoverTrackColor(ScrollbarColor::Auto)
    ));
}

#[test]
fn a_scrollbar_button_shape_and_track_press_are_closed_keyword_sets() {
    assert_eq!(
        single_property(".x { scrollbar-button-shape: triangle; }"),
        CssProperty::ScrollbarButtonShape(ScrollbarButtonShape::Triangle)
    );
    assert_eq!(
        single_property(".x { scrollbar-button-shape: none; }"),
        CssProperty::ScrollbarButtonShape(ScrollbarButtonShape::None)
    );
    assert_eq!(
        single_property(".x { scrollbar-track-press: drag; }"),
        CssProperty::ScrollbarTrackPress(ScrollbarTrackPress::Drag)
    );
    assert_eq!(
        single_property(".x { scrollbar-track-press: page; }"),
        CssProperty::ScrollbarTrackPress(ScrollbarTrackPress::Page)
    );
    for css in [
        ".x { scrollbar-button-shape: arrow; }",
        ".x { scrollbar-track-press: jump; }",
    ] {
        assert!(properties(css).is_empty(), "{css} must be refused");
    }
}

#[test]
fn a_scrollbar_button_takes_lengths_colours_and_a_step() {
    assert!(matches!(
        single_property(".x { scrollbar-button-breadth: 8px; }"),
        CssProperty::ScrollbarButtonBreadth(ScrollbarLength::Px(px)) if px == 8.0
    ));
    assert!(matches!(
        single_property(".x { scrollbar-button-tip-radius: 1.474px; }"),
        CssProperty::ScrollbarButtonTipRadius(ScrollbarLength::Px(px)) if px == 1.474
    ));
    assert!(matches!(
        single_property(".x { scrollbar-button-step: auto; }"),
        CssProperty::ScrollbarButtonStep(ScrollbarLength::Auto)
    ));
    assert!(matches!(
        single_property(".x { scrollbar-hover-button-color: rgb(255 255 255 / 0.429); }"),
        CssProperty::ScrollbarHoverButtonColor(ScrollbarColor::Color(c))
            if (c.a - 0.429).abs() < 1e-4
    ));
    assert!(properties(".x { scrollbar-active-button-shrink: -2px; }").is_empty());
}

/// Each entry names one part of the bar, then its duration, easing and delay
/// in any order, as a CSS transition does. A part no entry names jumps.
#[test]
fn a_scrollbar_transition_lists_the_parts_that_ease() {
    let CssProperty::ScrollbarTransition(transition) = single_property(
        ".x { scrollbar-transition: thumb-size 150ms ease-out 150ms, \
         button-color linear 0.15s, thumb-length 150ms; }",
    ) else {
        panic!("expected the scrollbar transition");
    };
    assert_eq!(
        transition.thumb_size,
        Some(ScrollbarMotion {
            duration: 0.15,
            delay: 0.15,
            timing: acacia_curve::Ease::EASE_OUT,
        })
    );
    assert_eq!(
        transition.button_color,
        Some(ScrollbarMotion {
            duration: 0.15,
            delay: 0.0,
            timing: acacia_curve::Ease::Linear,
        })
    );
    assert_eq!(
        transition.thumb_length,
        Some(ScrollbarMotion {
            duration: 0.15,
            delay: 0.0,
            timing: acacia_curve::Ease::EASE,
        })
    );
    assert_eq!(transition.button_width, None);
    assert_eq!(transition.button_height, None);

    assert_eq!(
        single_property(".x { scrollbar-transition: none; }"),
        CssProperty::ScrollbarTransition(ScrollbarTransition::default())
    );
    for css in [
        ".x { scrollbar-transition: opacity 150ms; }",
        ".x { scrollbar-transition: 150ms; }",
        ".x { scrollbar-transition: thumb-size -1s; }",
        ".x { scrollbar-transition: thumb-size 1s 1s 1s; }",
        ".x { scrollbar-transition: thumb-size 1s, none; }",
    ] {
        assert!(properties(css).is_empty(), "{css} must be refused");
    }
}

/// A document that writes none of the button, press or transition longhands
/// keeps the engine's own bar: no buttons, a press beside the thumb pages, and
/// nothing eases.
#[test]
fn the_initial_scrollbar_buttons_press_and_transition_are_the_engine_bar() {
    let bar = crate::computed::ComputedStyle::default().scrollbar;
    assert_eq!(bar.button_shape, ScrollbarButtonShape::None);
    assert_eq!(bar.track_press, ScrollbarTrackPress::Page);
    assert_eq!(bar.transition, ScrollbarTransition::default());
    assert_eq!(bar.button_step, ScrollbarLength::Auto);
}
