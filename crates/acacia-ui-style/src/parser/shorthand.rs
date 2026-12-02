use super::*;
/// Expands one shorthand declaration into the canonical longhands it sets.
pub(crate) type ShorthandExpander = for<'i> fn(&mut Parser<'i>) -> Result<Vec<CssProperty>, ()>;

/// One shorthand: its authored name, the expansion that replaces it, and the
/// longhands that expansion writes.
pub(crate) struct Shorthand {
    /// The authored CSS name.
    pub(crate) name: &'static str,
    /// Expands one declaration into the canonical longhands it sets.
    pub(crate) expand: ShorthandExpander,
    /// The longhands `expand` writes, by CSS name, in the order the cascade
    /// applies them. Pinned against the expansion by test.
    pub(crate) longhands: &'static [&'static str],
}

/// Every shorthand this runtime parses, with the expansion that replaces it.
///
/// This is the only list of shorthand names. A shorthand is expanded before the
/// cascade, so it has no stable identifier and is never a runtime mutation
/// target.
pub(crate) const SHORTHANDS: &[Shorthand] = &[
    Shorthand {
        name: "all",
        expand: expand_all,
        longhands: &[],
    },
    Shorthand {
        name: "flex",
        expand: expand_flex,
        longhands: &["flex-grow", "flex-shrink", "flex-basis"],
    },
    Shorthand {
        name: "gap",
        expand: expand_gap,
        longhands: &["row-gap", "column-gap"],
    },
    Shorthand {
        name: "overflow",
        expand: expand_overflow,
        longhands: &["overflow-x", "overflow-y"],
    },
    Shorthand {
        name: "overscroll-behavior",
        expand: expand_overscroll_behavior,
        longhands: &["overscroll-behavior-x", "overscroll-behavior-y"],
    },
    Shorthand {
        name: "margin",
        expand: expand_margin,
        longhands: &["margin-top", "margin-right", "margin-bottom", "margin-left"],
    },
    Shorthand {
        name: "padding",
        expand: expand_padding,
        longhands: &["padding-top", "padding-right", "padding-bottom", "padding-left"],
    },
    Shorthand {
        name: "border-width",
        expand: expand_border_width,
        longhands: &[
            "border-top-width",
            "border-right-width",
            "border-bottom-width",
            "border-left-width",
        ],
    },
    Shorthand {
        name: "border-color",
        expand: expand_border_color,
        longhands: &[
            "border-top-color",
            "border-right-color",
            "border-bottom-color",
            "border-left-color",
        ],
    },
    Shorthand {
        name: "border-radius",
        expand: expand_border_radius,
        longhands: &[
            "border-top-left-radius",
            "border-top-right-radius",
            "border-bottom-right-radius",
            "border-bottom-left-radius",
        ],
    },
    Shorthand {
        name: "border-image",
        expand: expand_border_image,
        longhands: &[
            "border-image-source",
            "border-image-slice",
            "border-image-width",
            "border-image-repeat",
        ],
    },
    Shorthand {
        name: "transition",
        expand: expand_transition,
        longhands: &[
            "transition-property",
            "transition-duration",
            "transition-timing-function",
            "transition-delay",
        ],
    },
    Shorthand {
        name: "animation",
        expand: expand_animation,
        longhands: &[
            "animation-name",
            "animation-duration",
            "animation-timing-function",
            "animation-delay",
            "animation-iteration-count",
            "animation-direction",
            "animation-fill-mode",
            "animation-play-state",
        ],
    },
    Shorthand {
        name: "text-decoration",
        expand: expand_text_decoration,
        longhands: &[
            "text-decoration-line",
            "text-decoration-color",
            "text-decoration-thickness",
            "text-decoration-style",
        ],
    },
    Shorthand {
        name: "outline",
        expand: expand_outline,
        longhands: &["outline-width", "outline-color", "outline-style"],
    },
    Shorthand {
        name: "text-stroke",
        expand: super::text_paint::expand_text_stroke,
        longhands: &["text-stroke-width", "text-stroke-color"],
    },
    Shorthand {
        name: "audio-cue-hover",
        expand: |i| expand_audio_cue_shorthand(i, CssProperty::AudioCueHoverStart),
        longhands: &["audio-cue-hover-start"],
    },
    Shorthand {
        name: "audio-cue-press",
        expand: |i| expand_audio_cue_shorthand(i, CssProperty::AudioCuePressStart),
        longhands: &["audio-cue-press-start"],
    },
    Shorthand {
        name: "audio-cue-focus",
        expand: |i| expand_audio_cue_shorthand(i, CssProperty::AudioCueFocusStart),
        longhands: &["audio-cue-focus-start"],
    },
    Shorthand {
        name: "audio-cue-popup",
        expand: |i| expand_audio_cue_shorthand(i, CssProperty::AudioCuePopupStart),
        longhands: &["audio-cue-popup-start"],
    },
    Shorthand {
        name: "audio-cue-drag",
        expand: |i| expand_audio_cue_shorthand(i, CssProperty::AudioCueDragStart),
        longhands: &["audio-cue-drag-start"],
    },
    Shorthand {
        name: "audio-cue-drag-over",
        expand: |i| expand_audio_cue_shorthand(i, CssProperty::AudioCueDragOverStart),
        longhands: &["audio-cue-drag-over-start"],
    },
    Shorthand {
        name: "audio-cue-mount",
        expand: |i| expand_audio_cue_shorthand(i, CssProperty::AudioCueMountStart),
        longhands: &["audio-cue-mount-start"],
    },
];

fn expand_audio_cue_shorthand<'i>(
    input: &mut Parser<'i>,
    wrap: fn(AudioCue) -> CssProperty,
) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![wrap(parse_audio_cue(input)?)])
}

/// The expansion for `name`, when `name` is a shorthand.
pub(crate) fn shorthand_expander(name: &str) -> Option<ShorthandExpander> {
    SHORTHANDS
        .iter()
        .find(|shorthand| shorthand.name.eq_ignore_ascii_case(name))
        .map(|shorthand| shorthand.expand)
}

/// The canonical lowercase CSS name for `name`, when `name` is a shorthand.
pub(crate) fn shorthand_canonical_name(name: &str) -> Option<&'static str> {
    SHORTHANDS
        .iter()
        .find(|shorthand| shorthand.name.eq_ignore_ascii_case(name))
        .map(|shorthand| shorthand.name)
}

fn expand_all<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    if ident.eq_ignore_ascii_case("initial") {
        return Ok(crate::property::registry::longhands()
            .iter()
            .filter(|descriptor| descriptor.name() != "direction")
            .map(|descriptor| descriptor.initial_property())
            .collect());
    }
    Err(())
}

fn expand_flex<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let (grow, shrink, basis) = parse_flex_components(input)?;
    Ok(vec![
        CssProperty::FlexGrow(grow),
        CssProperty::FlexShrink(shrink),
        CssProperty::FlexBasis(basis),
    ])
}

/// `gap: <row-gap> <column-gap>?`. One value sets both axes.
fn expand_gap<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let row = parse_gap(input)?;
    let column = input.try_parse(parse_gap).unwrap_or(row);
    Ok(vec![CssProperty::RowGap(row), CssProperty::ColumnGap(column)])
}

/// `transition: none | <single-transition>#`.
///
/// The shorthand writes all four lists, so a component no entry mentions is
/// written as its own initial value instead of being left as it was.
fn expand_transition<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let lists = parse_transition_shorthand(input)?;
    Ok(vec![
        CssProperty::TransitionProperty(lists.targets),
        CssProperty::TransitionDuration(lists.durations),
        CssProperty::TransitionTimingFunction(lists.timings),
        CssProperty::TransitionDelay(lists.delays),
    ])
}

/// `animation: <single-animation>#`.
///
/// The shorthand writes all eight lists, so a component no entry mentions is
/// written as its own initial value instead of being left as it was.
fn expand_animation<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let lists = parse_animation_shorthand(input)?;
    Ok(vec![
        CssProperty::AnimationName(lists.names),
        CssProperty::AnimationDuration(lists.durations),
        CssProperty::AnimationTimingFunction(lists.timings),
        CssProperty::AnimationDelay(lists.delays),
        CssProperty::AnimationIterationCount(lists.iteration_counts),
        CssProperty::AnimationDirection(lists.directions),
        CssProperty::AnimationFillMode(lists.fill_modes),
        CssProperty::AnimationPlayState(lists.play_states),
    ])
}

/// `overflow: <overflow-x> <overflow-y>?`. One value sets both axes.
fn expand_overflow<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let x = parse_overflow(input)?;
    let y = input.try_parse(parse_overflow).unwrap_or(x);
    Ok(vec![CssProperty::OverflowX(x), CssProperty::OverflowY(y)])
}

fn expand_overscroll_behavior<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let x = parse_overscroll(input)?;
    let y = input.try_parse(parse_overscroll).unwrap_or(x);
    Ok(vec![
        CssProperty::OverscrollBehaviorX(x),
        CssProperty::OverscrollBehaviorY(y),
    ])
}

fn expand_margin<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let (t, r, b, l) = expand_four(parse_shorthand_lpa(input)?)?;
    Ok(vec![
        CssProperty::MarginTop(t),
        CssProperty::MarginRight(r),
        CssProperty::MarginBottom(b),
        CssProperty::MarginLeft(l),
    ])
}

fn expand_padding<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let (t, r, b, l) = expand_four(parse_shorthand_lp(input)?)?;
    Ok(vec![
        CssProperty::PaddingTop(t),
        CssProperty::PaddingRight(r),
        CssProperty::PaddingBottom(b),
        CssProperty::PaddingLeft(l),
    ])
}

fn expand_border_width<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let (t, r, b, l) = expand_four(parse_shorthand_lp(input)?)?;
    Ok(vec![
        CssProperty::BorderTopWidth(t),
        CssProperty::BorderRightWidth(r),
        CssProperty::BorderBottomWidth(b),
        CssProperty::BorderLeftWidth(l),
    ])
}

fn expand_border_radius<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let (tl, tr, br, bl) = expand_four(parse_shorthand_lp(input)?)?;
    Ok(vec![
        CssProperty::BorderTopLeftRadius(tl),
        CssProperty::BorderTopRightRadius(tr),
        CssProperty::BorderBottomRightRadius(br),
        CssProperty::BorderBottomLeftRadius(bl),
    ])
}

fn expand_border_color<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_color) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() {
        return Err(());
    }
    let (t, r, b, l) = expand_four(values)?;
    Ok(vec![
        CssProperty::BorderTopColor(t),
        CssProperty::BorderRightColor(r),
        CssProperty::BorderBottomColor(b),
        CssProperty::BorderLeftColor(l),
    ])
}

// ---------------------------------------------------------------------------
// border-image (nine-slice)
// ---------------------------------------------------------------------------

pub(crate) fn parse_border_image_slice_value<'i>(input: &mut Parser<'i>) -> Result<BorderImageSliceValue, ()> {
    if let Ok(pct) = input.try_parse(|i| i.expect_percentage()) {
        return Ok(BorderImageSliceValue::Percent(pct * 100.0));
    }
    let n = input.expect_number().map_err(|_| ())?;
    Ok(BorderImageSliceValue::Number(n))
}

pub(crate) fn sides_from_four<T>((t, r, b, l): (T, T, T, T)) -> Sides<T> {
    Sides {
        top: t,
        right: r,
        bottom: b,
        left: l,
    }
}

/// `border-image-slice`: 1-4 numbers/percentages plus an optional `fill` keyword
/// (which may appear before or after the values).
pub(crate) fn parse_border_image_slice<'i>(input: &mut Parser<'i>) -> Result<(Sides<BorderImageSliceValue>, bool), ()> {
    let mut fill = input.try_parse(|i| i.expect_ident_matching("fill")).is_ok();
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_border_image_slice_value) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if !fill {
        fill = input.try_parse(|i| i.expect_ident_matching("fill")).is_ok();
    }
    if values.is_empty() {
        return Err(());
    }
    Ok((sides_from_four(expand_four(values)?), fill))
}

pub(crate) fn parse_border_image_width_value<'i>(input: &mut Parser<'i>) -> Result<BorderImageWidthValue, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(BorderImageWidthValue::Auto);
    }
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension { value, ref unit, .. } if unit.eq_ignore_ascii_case("px") => {
            Ok(BorderImageWidthValue::Px(value))
        }
        Token::Number { value, .. } => Ok(BorderImageWidthValue::Number(value)),
        _ => Err(()),
    }
}

/// `border-image-width`: 1-4 of `<length-px> | <number> | auto`. Percentages are
/// not honored in v1.
pub(crate) fn parse_border_image_width<'i>(input: &mut Parser<'i>) -> Result<Sides<BorderImageWidthValue>, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_border_image_width_value) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() {
        return Err(());
    }
    Ok(sides_from_four(expand_four(values)?))
}

/// The shorthand's `border-image-repeat` component is the longhand's own
/// grammar, so the keywords it accepts are written down once.
fn parse_border_image_repeat<'i>(input: &mut Parser<'i>) -> Result<CssProperty, ()> {
    crate::property::registry::descriptor_by_name("border-image-repeat")
        .expect("border-image-repeat is a longhand")
        .parse(input)
        .map_err(|_| ())
}

/// `border-image-outset` is parsed and ignored because it has no stored value.
pub(crate) fn parse_border_image_outset_ignore<'i>(input: &mut Parser<'i>) -> Result<(), ()> {
    let mut count = 0;
    for _ in 0..4 {
        let ok = input
            .try_parse(|i| {
                let t = i.next().map_err(|_| ())?;
                match *t {
                    Token::Dimension { ref unit, .. } if unit.eq_ignore_ascii_case("px") => Ok(()),
                    Token::Number { .. } => Ok(()),
                    _ => Err(()),
                }
            })
            .is_ok();
        if ok {
            count += 1;
        } else {
            break;
        }
    }
    if count == 0 { Err(()) } else { Ok(()) }
}

/// The slice component of the `border-image` shorthand, plus an optional
/// `/ <width> [/ <outset>]` tail. The outset is parsed and discarded.
#[allow(clippy::type_complexity)]
pub(crate) fn parse_border_image_slice_group<'i>(
    input: &mut Parser<'i>,
) -> Result<
    (
        (Sides<BorderImageSliceValue>, bool),
        Option<Sides<BorderImageWidthValue>>,
    ),
    (),
> {
    let slice = parse_border_image_slice(input)?;
    let mut width = None;
    if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        width = input.try_parse(parse_border_image_width).ok();
        if input.try_parse(|i| i.expect_delim('/')).is_ok() {
            let _ = input.try_parse(parse_border_image_outset_ignore);
        }
    }
    Ok((slice, width))
}

/// `border-image` shorthand: `<source> || <slice> [ / <width> [ / <outset> ] ] ||
/// <repeat>`, components in any order. Unspecified sub-properties reset to their
/// initial values, per CSS shorthand semantics, so the expansion always writes
/// every border-image longhand.
fn expand_border_image<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut source: Option<String> = None;
    let mut slice: Option<(Sides<BorderImageSliceValue>, bool)> = None;
    let mut width: Option<Sides<BorderImageWidthValue>> = None;
    let mut saw_repeat = false;

    let mut progressed = true;
    while progressed {
        progressed = false;
        if source.is_none()
            && let Ok(s) = input.try_parse(parse_image_url)
        {
            source = Some(s);
            progressed = true;
            continue;
        }
        if slice.is_none()
            && let Ok((s, w)) = input.try_parse(parse_border_image_slice_group)
        {
            slice = Some(s);
            if w.is_some() {
                width = w;
            }
            progressed = true;
            continue;
        }
        if !saw_repeat && input.try_parse(parse_border_image_repeat).is_ok() {
            saw_repeat = true;
            progressed = true;
        }
    }

    if source.is_none() && slice.is_none() && width.is_none() && !saw_repeat {
        return Err(());
    }

    let initial = BorderImage::default();
    let (slice_sides, fill) = slice.unwrap_or((initial.slice, initial.fill));
    Ok(vec![
        CssProperty::BorderImageSource(source.unwrap_or(initial.source)),
        CssProperty::BorderImageSlice((slice_sides, fill)),
        CssProperty::BorderImageWidth(width.unwrap_or(initial.width)),
        CssProperty::BorderImageRepeat(BorderImageRepeat::Stretch),
    ])
}

/// Expand 1-4 values to (top, right, bottom, left) per CSS shorthand rules.
pub(crate) fn expand_four<T: Copy>(values: Vec<T>) -> Result<(T, T, T, T), ()> {
    match values.len() {
        1 => Ok((values[0], values[0], values[0], values[0])),
        2 => Ok((values[0], values[1], values[0], values[1])),
        3 => Ok((values[0], values[1], values[2], values[1])),
        4 => Ok((values[0], values[1], values[2], values[3])),
        _ => Err(()),
    }
}

pub(crate) fn parse_shorthand_lpa<'i>(input: &mut Parser<'i>) -> Result<Vec<LengthPercentageAuto>, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_length_percentage_auto) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() { Err(()) } else { Ok(values) }
}

pub(crate) fn parse_shorthand_lp<'i>(input: &mut Parser<'i>) -> Result<Vec<LengthPercentage>, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_length_percentage) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() { Err(()) } else { Ok(values) }
}

/// `text-decoration: <line> || <style> || <color> || <thickness>`. Each part may
/// appear once, in any order; the parts left out reset to their initial values,
/// as a CSS shorthand does.
fn expand_text_decoration<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut line = None;
    let mut color = None;
    let mut thickness = None;
    let mut style = None;
    while !input.is_exhausted() {
        if line.is_none()
            && let Ok(value) = input.try_parse(parse_text_decoration_line)
        {
            line = Some(value);
            continue;
        }
        if style.is_none()
            && let Ok(value) = input.try_parse(parse_text_decoration_style)
        {
            style = Some(value);
            continue;
        }
        if thickness.is_none()
            && let Ok(value) = input.try_parse(parse_text_decoration_thickness)
        {
            thickness = Some(value);
            continue;
        }
        if color.is_none()
            && let Ok(value) = input.try_parse(parse_color_or_current)
        {
            color = Some(value);
            continue;
        }
        return Err(());
    }
    if line.is_none() && color.is_none() && thickness.is_none() && style.is_none() {
        return Err(());
    }
    Ok(vec![
        CssProperty::TextDecorationLine(line.unwrap_or_default()),
        CssProperty::TextDecorationColor(color.unwrap_or_default()),
        CssProperty::TextDecorationThickness(thickness.unwrap_or_default()),
        CssProperty::TextDecorationStyle(style.unwrap_or_default()),
    ])
}

/// `outline: <'outline-width'> || <'outline-style'> || <'outline-color'>`, in
/// any order, each written at most once.
///
/// `outline-offset` is not part of the shorthand: CSS keeps it out because it
/// says where the outline goes rather than what it looks like, and a shorthand
/// resets every longhand it names. Anything the declaration leaves out is reset
/// to its own initial value, so `outline: red` draws nothing until a style asks
/// for one.
fn expand_outline<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut width = None;
    let mut style = None;
    let mut color = None;
    while !input.is_exhausted() {
        if style.is_none()
            && let Ok(value) = input.try_parse(parse_outline_style)
        {
            style = Some(value);
            continue;
        }
        if width.is_none()
            && let Ok(value) = input.try_parse(parse_outline_width)
        {
            width = Some(value);
            continue;
        }
        if color.is_none()
            && let Ok(value) = input.try_parse(parse_color_or_current)
        {
            color = Some(value);
            continue;
        }
        return Err(());
    }
    if width.is_none() && style.is_none() && color.is_none() {
        return Err(());
    }
    Ok(vec![
        CssProperty::OutlineWidth(width.unwrap_or_default()),
        CssProperty::OutlineColor(color.unwrap_or_default()),
        CssProperty::OutlineStyle(style.unwrap_or_default()),
    ])
}
