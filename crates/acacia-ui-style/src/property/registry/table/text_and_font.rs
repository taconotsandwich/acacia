//! Text and font rows: identifiers 170-189.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_text_and_font {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        170, "color", Color -> color,
            grammar grammar!(parse_color => CssProperty::Color),
            initial "black",
            inherit yes,
            animate Color,
            kinds [Color], editor control::COLOR, damage PAINT;

        171, "font-family", FontFamily -> font_family,
            grammar grammar!(parse_font_family => CssProperty::FontFamily),
            initial "sans-serif",
            inherit yes,
            kinds [String], editor control::TEXT, damage LAYOUT | PAINT;

        // A percentage resolves against the font size in force, which is the
        // inherited one until this property overrides it.
        172, "font-size", FontSize -> font_size,
            grammar grammar!(parse_length_percentage => CssProperty::FontSize),
            initial "16px",
            inherit yes,
            animate Number,
            apply |style: &mut ComputedStyle, declaration: &CssProperty| {
                if let CssProperty::FontSize(value) = declaration {
                    style.font_size = value.resolve(style.font_size).max(0.0);
                }
            },
            // A percentage is spent against the parent's size as it is
            // written, so what is stored, and so what is read, is pixels.
            read |style: &ComputedStyle| {
                CssProperty::FontSize(LengthPercentage::Px(style.font_size))
            },
            kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT | PAINT;

        173, "font-weight", FontWeight -> font_weight,
            grammar grammar!(parse_font_weight => CssProperty::FontWeight),
            initial "400",
            inherit yes,
            animate Number with (
                |style| Some(::acacia_value::Value::from_f32(f32::from(style.font_weight))),
                |style, value| {
                    if let ::acacia_value::Value::Float(v) = value {
                        style.font_weight = (*v as f32).clamp(1.0, 1000.0).round() as u16;
                    }
                }
            ),
            kinds [Number], editor control::FONT_WEIGHT, damage LAYOUT | PAINT;

        174, "line-height", LineHeight -> line_height,
            grammar grammar!(parse_line_height => CssProperty::LineHeight, values ["normal"]),
            initial "normal",
            inherit yes,
            animate Number,
            kinds [Keyword, Number, LengthPercentage], editor control::TEXT,
            damage LAYOUT | PAINT;

        175, "text-align", TextAlign -> text_align_spec,
            grammar keywords!(CssProperty::TextAlign {
                "start" => TextAlignSpec::Start,
                "end" => TextAlignSpec::End,
                "left" => TextAlignSpec::Left,
                "center" => TextAlignSpec::Center,
                "right" => TextAlignSpec::Right,
                "justify" => TextAlignSpec::Justify,
            }),
            initial "start",
            inherit yes,
            apply |style, declaration| {
                if let CssProperty::TextAlign(value) = declaration {
                    style.text_align_spec = *value;
                    style.text_align = value.resolve(style.direction);
                }
            },
            changed |old, new| {
                old.text_align_spec != new.text_align_spec || old.text_align != new.text_align
            },
            read |style| CssProperty::TextAlign(style.text_align_spec),
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        176, "white-space", WhiteSpace -> white_space,
            grammar keywords!(CssProperty::WhiteSpace {
                "normal" => WhiteSpace::Normal,
                "nowrap" => WhiteSpace::Nowrap,
                "pre" => WhiteSpace::Pre,
                "pre-wrap" => WhiteSpace::PreWrap,
                "pre-line" => WhiteSpace::PreLine,
                "break-spaces" => WhiteSpace::BreakSpaces,
            }),
            initial "normal",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        // Tracking is added to every shaped cluster's advance, so it moves line
        // breaks as well as ink. No length control offers `normal`, so an editor
        // gets the free-text control.
        177, "letter-spacing", LetterSpacing -> letter_spacing,
            grammar grammar!(parse_text_spacing => CssProperty::LetterSpacing, values ["normal"]),
            initial "normal",
            inherit yes,
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::TEXT, damage LAYOUT | PAINT;

        // Word spacing lands only on the word separators the shaper recognises, so
        // it widens the gaps between words without touching the words themselves.
        // It moves line breaks for the same reason tracking does.
        178, "word-spacing", WordSpacing -> word_spacing,
            grammar grammar!(parse_text_spacing => CssProperty::WordSpacing, values ["normal"]),
            initial "normal",
            inherit yes,
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::TEXT, damage LAYOUT | PAINT;

        // Both break policies are handed to the shaper, which turns them into the
        // line breaker's mode before it measures, so a change relays out as well
        // as repaints.
        179, "overflow-wrap", OverflowWrap -> overflow_wrap,
            grammar keywords!(CssProperty::OverflowWrap {
                "normal" => OverflowWrap::Normal,
                "break-word" => OverflowWrap::BreakWord,
                "anywhere" => OverflowWrap::Anywhere,
            }),
            initial "normal",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        180, "word-break", WordBreak -> word_break,
            grammar keywords!(CssProperty::WordBreak {
                "normal" => WordBreak::Normal,
                "break-all" => WordBreak::BreakAll,
                "keep-all" => WordBreak::KeepAll,
            }),
            initial "normal",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        // How a line ends is the block container's decision rather than the text's,
        // which is why this is the one text row that does not inherit: an inline
        // span inside an elided box does not elide a line of its own. The shaper
        // applies it after the line breaks are settled, so it changes the shape
        // stored for paint and has to relay out to be re-derived.
        181, "text-overflow", TextOverflow -> text_overflow,
            grammar keywords!(CssProperty::TextOverflow {
                "clip" => TextOverflow::Clip,
                "ellipsis" => TextOverflow::Ellipsis,
            }),
            initial "clip",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        // The three decoration rows inherit, which CSS does not do: CSS keeps them
        // on the decorating box and propagates the rule it draws onto the text of
        // its in-flow descendants. Each text run here paints with its own computed
        // style, so inheriting is what carries an ancestor's rule across the runs
        // it covers. A rule is drawn from the shaped runs already on the line and
        // never moves one, so all three damage paint alone.
        182, "text-decoration-line", TextDecorationLine -> text_decoration_line,
            grammar grammar!(
                parse_text_decoration_line => CssProperty::TextDecorationLine,
                values ["none", "underline", "overline", "line-through"]
            ),
            initial "none",
            kinds [Keyword], editor control::TEXT, damage PAINT;

        183, "text-decoration-color", TextDecorationColor -> text_decoration_color,
            grammar grammar!(
                parse_color_or_current => CssProperty::TextDecorationColor,
                values ["currentcolor"]
            ),
            initial "currentcolor",
            animate Color with (
                |style| $crate::animation::color_or_current_read(style.text_decoration_color, style.color),
                |style, value| {
                    $crate::animation::color_or_current_write(&mut style.text_decoration_color, style.color, value);
                }
            ),
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        // `auto` is the font's own thickness for the rule being drawn, so the
        // initial value follows the face the text shaped in.
        184, "text-decoration-thickness", TextDecorationThickness -> text_decoration_thickness,
            grammar grammar!(
                parse_text_decoration_thickness => CssProperty::TextDecorationThickness,
                values ["auto"]
            ),
            initial "auto",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::TEXT, damage PAINT;

        // The style is how a rule is drawn, not where it goes: every style is drawn
        // from the placement the font already stated, so this changes ink alone.
        185, "text-decoration-style", TextDecorationStyle -> text_decoration_style,
            grammar keywords!(CssProperty::TextDecorationStyle {
                "solid" => TextDecorationStyle::Solid,
                "double" => TextDecorationStyle::Double,
                "dotted" => TextDecorationStyle::Dotted,
                "dashed" => TextDecorationStyle::Dashed,
                "wavy" => TextDecorationStyle::Wavy,
            }),
            initial "solid",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        // The base direction is handed to the shaper, which reads it before it
        // breaks lines, so a change reshapes as well as repaints. Per CSS Writing
        // Modes, initial `direction` is `ltr`.
        186, "direction", Direction -> direction,
            grammar keywords!(CssProperty::Direction {
                "auto" => Direction::Auto,
                "ltr" => Direction::Ltr,
                "rtl" => Direction::Rtl,
            }),
            initial "ltr",
            inherit yes,
            apply |style, declaration| {
                if let CssProperty::Direction(value) = declaration {
                    style.direction = *value;
                    style.text_align = style.text_align_spec.resolve(style.direction);
                }
            },
            read |style| CssProperty::Direction(style.direction),
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        // The transform is applied while the text is prepared, so the shaper only
        // ever sees the transformed text: it decides the measured width and the
        // line breaks as much as the ink, which is why a change relays out.
        187, "text-transform", TextTransform -> text_transform,
            grammar keywords!(CssProperty::TextTransform {
                "none" => TextTransform::None,
                "uppercase" => TextTransform::Uppercase,
                "lowercase" => TextTransform::Lowercase,
                "capitalize" => TextTransform::Capitalize,
            }),
            initial "none",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        // The slant picks the face the text is set in, so it changes the advances
        // as well as the ink: a real italic is a different design with its own
        // widths, and a synthesized one is skewed after the outline is chosen.
        188, "font-style", FontStyle -> font_style,
            grammar grammar!(parse_font_style => CssProperty::FontStyle,
                values ["normal", "italic", "oblique"]),
            initial "normal",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        }
    };
}
