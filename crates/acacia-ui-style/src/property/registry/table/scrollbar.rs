//! Scrollbar rows: identifiers 280-302.
//!
//! How a box that scrolls draws its bars. A bar is no node, so nothing styles
//! it but its owner: these are read on the box that scrolls, where its bars
//! are painted and pointed at, and nowhere else. Every one starts as `auto`,
//! `none` or `page`, which is the engine's own bar, and inherits, as `scrollbar-visibility`
//! does, so one rule at the top of a screen styles every list under it. A bar
//! is drawn over the box's own edge, so none of them lays anything out again.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_scrollbar {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // How deep the strip along the box's far edge is; `auto` is 12px.
        280, "scrollbar-size", ScrollbarSize -> scrollbar.size,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarSize,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // How deep the thumb is at rest; `auto` fills the strip inside the
        // thumb's inset.
        281, "scrollbar-thumb-size", ScrollbarThumbSize -> scrollbar.thumb_size,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarThumbSize,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // How deep the thumb is while the bar is hovered or its thumb held;
        // `auto` keeps the size it has at rest.
        282, "scrollbar-hover-thumb-size", ScrollbarHoverThumbSize -> scrollbar.hover_thumb_size,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarHoverThumbSize,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // The shortest the thumb is drawn, so a long page still leaves
        // something to take hold of; `auto` is 24px.
        283, "scrollbar-thumb-min-length", ScrollbarThumbMinLength -> scrollbar.thumb_min_length,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarThumbMinLength,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // How far short of either end of the strip the thumb's travel stops;
        // `auto` is none.
        284, "scrollbar-track-inset", ScrollbarTrackInset -> scrollbar.track_inset,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarTrackInset,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // How far in from the box's edge the thumb sits; `auto` is none.
        285, "scrollbar-thumb-inset", ScrollbarThumbInset -> scrollbar.thumb_inset,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarThumbInset,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // How round the strip and the thumb are, each held to half its own
        // depth; `auto` is square.
        286, "scrollbar-radius", ScrollbarRadius -> scrollbar.radius,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarRadius,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // `auto` is a dark thumb that reads on any light surface.
        287, "scrollbar-thumb-color", ScrollbarThumbColor -> scrollbar.thumb_color,
            grammar grammar!(parse_auto_color => CssProperty::ScrollbarThumbColor,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        // The strip at rest; `auto` is a faint shade over the content.
        288, "scrollbar-track-color", ScrollbarTrackColor -> scrollbar.track_color,
            grammar grammar!(parse_auto_color => CssProperty::ScrollbarTrackColor,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        // The strip while the bar is hovered or its thumb held; `auto` keeps
        // the colour it has at rest.
        289, "scrollbar-hover-track-color", ScrollbarHoverTrackColor -> scrollbar.hover_track_color,
            grammar grammar!(parse_auto_color => CssProperty::ScrollbarHoverTrackColor,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        // What each end of the strip draws, shown only while the bar is
        // hovered: nothing, or a rounded triangle pointing toward its end.
        290, "scrollbar-button-shape", ScrollbarButtonShape -> scrollbar.button_shape,
            grammar keywords!(CssProperty::ScrollbarButtonShape {
                "none" => ScrollbarButtonShape::None,
                "triangle" => ScrollbarButtonShape::Triangle,
            }),
            initial "none",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        // How wide a button is across the bar; `auto` is half the strip.
        291, "scrollbar-button-breadth", ScrollbarButtonBreadth -> scrollbar.button_breadth,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarButtonBreadth,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // How long a button is along the bar; `auto` is three quarters of its
        // breadth.
        292, "scrollbar-button-length", ScrollbarButtonLength -> scrollbar.button_length,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarButtonLength,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // How far in from its end of the strip a button sits; `auto` is as far
        // as it sits from either side.
        293, "scrollbar-button-inset", ScrollbarButtonInset -> scrollbar.button_inset,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarButtonInset,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // How round the corners of a button that face the thumb are; `auto` is
        // sharp.
        294, "scrollbar-button-radius", ScrollbarButtonRadius -> scrollbar.button_radius,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarButtonRadius,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // How round a button's tip is; `auto` is its corners' radius.
        295, "scrollbar-button-tip-radius", ScrollbarButtonTipRadius -> scrollbar.button_tip_radius,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarButtonTipRadius,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // A button at rest; `auto` is the thumb's colour.
        296, "scrollbar-button-color", ScrollbarButtonColor -> scrollbar.button_color,
            grammar grammar!(parse_auto_color => CssProperty::ScrollbarButtonColor,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        // A button under the pointer; `auto` keeps its colour at rest.
        297, "scrollbar-hover-button-color", ScrollbarHoverButtonColor -> scrollbar.hover_button_color,
            grammar grammar!(parse_auto_color => CssProperty::ScrollbarHoverButtonColor,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        // A button held down; `auto` keeps its hovered colour.
        298, "scrollbar-active-button-color", ScrollbarActiveButtonColor -> scrollbar.active_button_color,
            grammar grammar!(parse_auto_color => CssProperty::ScrollbarActiveButtonColor,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        // How much narrower a button is drawn while held down, its height
        // keeping its proportions; `auto` is none.
        299, "scrollbar-active-button-shrink", ScrollbarActiveButtonShrink -> scrollbar.active_button_shrink,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarActiveButtonShrink,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // How far a click on a button moves the box; `auto` is one line. Read
        // when the click lands, so a change repaints nothing.
        300, "scrollbar-button-step", ScrollbarButtonStep -> scrollbar.button_step,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarButtonStep,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage NONE;

        // What a press beside the thumb does: page toward it, or nothing until
        // the pointer drags, which then moves the box at the thumb's rate. Read
        // when the press lands, so a change repaints nothing.
        301, "scrollbar-track-press", ScrollbarTrackPress -> scrollbar.track_press,
            grammar keywords!(CssProperty::ScrollbarTrackPress {
                "page" => ScrollbarTrackPress::Page,
                "drag" => ScrollbarTrackPress::Drag,
            }),
            initial "page",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage NONE;

        // Which parts of the bar ease to a new value, and how. Declaring one
        // moves nothing by itself; a part that moves repaints the bar.
        302, "scrollbar-transition", ScrollbarTransition -> scrollbar.transition,
            grammar grammar!(parse_scrollbar_transition => CssProperty::ScrollbarTransition,
                values ["none"]),
            initial "none",
            inherit yes,
            kinds [Keyword], editor control::TEXT, damage NONE;

        303, "scrollbar-width", ScrollbarWidth -> scrollbar_width,
            grammar keywords!(CssProperty::ScrollbarWidth {
                "auto" => ScrollbarWidth::Auto,
                "thin" => ScrollbarWidth::Thin,
                "none" => ScrollbarWidth::None,
            }),
            initial "auto",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        304, "scrollbar-color", ScrollbarColor -> scrollbar_color,
            grammar grammar!(parse_scrollbar_colors => CssProperty::ScrollbarColor),
            initial "auto",
            inherit yes,
            kinds [], editor control::TEXT, damage PAINT;

        305, "scrollbar-gutter", ScrollbarGutter -> scrollbar_gutter,
            grammar grammar!(parse_scrollbar_gutter => CssProperty::ScrollbarGutter,
                values ["auto", "stable", "stable both-edges"]),
            initial "auto",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        }
    };
}
