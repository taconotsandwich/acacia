//! The canonical longhand rows.
//!
//! Every fact about a longhand lives on its row. Nothing outside this file
//! decides how a property parses, what it starts as, whether it inherits, what
//! it damages, how it interpolates, or how an editor edits it.

use super::{control, UiGrammar, UiPropertyDescriptor};
use crate::computed::ComputedStyle;
use crate::parser::advanced::*;
use crate::parser::shorthand::*;
use crate::parser::values::*;
use crate::property::*;

properties! {
    // Box and stacking: 1-19.

    1, "display", Display -> display,
        grammar keywords!(CssProperty::Display {
            "block" => Display::Block,
            "flex" => Display::Flex,
            "grid" => Display::Grid,
            "none" => Display::None,
        }),
        initial "block",
        kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

    2, "position", Position -> position,
        grammar keywords!(CssProperty::Position {
            "static" => Position::Static,
            "relative" => Position::Relative,
            "absolute" => Position::Absolute,
        }),
        initial "static",
        kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

    3, "overflow", Overflow -> overflow,
        grammar keywords!(CssProperty::Overflow {
            "visible" => Overflow::Visible,
            "hidden" => Overflow::Hidden,
            "scroll" => Overflow::Scroll,
        }),
        initial "visible",
        kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

    // Inherited: a hidden element still occupies layout space and paints
    // nothing, while a visible descendant of a hidden ancestor reveals itself.
    4, "visibility", Visibility -> visibility,
        grammar keywords!(CssProperty::Visibility {
            "visible" => Visibility::Visible,
            "hidden" => Visibility::Hidden,
        }),
        initial "visible",
        inherit yes,
        kinds [Keyword], editor control::KEYWORD, damage PAINT;

    // Hit testing reads this live, so a change rebuilds nothing.
    5, "pointer-events", PointerEvents -> pointer_events,
        grammar keywords!(CssProperty::PointerEvents {
            "auto" => PointerEvents::Auto,
            "none" => PointerEvents::None,
        }),
        initial "auto",
        inherit yes,
        kinds [Keyword], editor control::KEYWORD, damage NONE;

    // The pointer reads this live, so a change rebuilds nothing.
    6, "cursor", Cursor -> cursor,
        grammar keywords!(CssProperty::Cursor {
            "default" => Cursor::Default,
            "pointer" => Cursor::Pointer,
            "text" => Cursor::Text,
            "grab" => Cursor::Grab,
            "grabbing" => Cursor::Grabbing,
            "not-allowed" => Cursor::NotAllowed,
            "none" => Cursor::CursorNone,
        }),
        initial "default",
        inherit yes,
        kinds [Keyword], editor control::KEYWORD, damage NONE;

    7, "z-index", ZIndex -> z_index,
        grammar grammar!(parse_z_index => CssProperty::ZIndex),
        initial "auto",
        kinds [Keyword, Integer], editor control::INTEGER, damage PAINT;

    // Flex: 20-39.

    20, "flex-direction", FlexDirection -> flex_direction,
        grammar keywords!(CssProperty::FlexDirection {
            "row" => FlexDirection::Row,
            "column" => FlexDirection::Column,
            "row-reverse" => FlexDirection::RowReverse,
            "column-reverse" => FlexDirection::ColumnReverse,
        }),
        initial "row",
        kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

    21, "flex-wrap", FlexWrap -> flex_wrap,
        grammar keywords!(CssProperty::FlexWrap {
            "nowrap" => FlexWrap::NoWrap,
            "wrap" => FlexWrap::Wrap,
            "wrap-reverse" => FlexWrap::WrapReverse,
        }),
        initial "nowrap",
        kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

    22, "justify-content", JustifyContent -> justify_content,
        grammar keywords!(CssProperty::JustifyContent {
            "flex-start" => JustifyContent::FlexStart,
            "flex-end" => JustifyContent::FlexEnd,
            "center" => JustifyContent::Center,
            "space-between" => JustifyContent::SpaceBetween,
            "space-around" => JustifyContent::SpaceAround,
            "space-evenly" => JustifyContent::SpaceEvenly,
        }),
        initial "flex-start",
        kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

    23, "align-items", AlignItems -> align_items,
        grammar keywords!(CssProperty::AlignItems {
            "flex-start" => AlignItems::FlexStart,
            "flex-end" => AlignItems::FlexEnd,
            "center" => AlignItems::Center,
            "stretch" => AlignItems::Stretch,
            "baseline" => AlignItems::Baseline,
        }),
        initial "stretch",
        kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

    // `auto` defers to the parent's `align-items`, so it is stored as no value
    // of its own rather than as a copy of the parent's.
    24, "align-self", AlignSelf -> align_self,
        grammar keywords!(CssProperty::AlignSelf {
            "auto" => None,
            "flex-start" => Some(AlignItems::FlexStart),
            "flex-end" => Some(AlignItems::FlexEnd),
            "center" => Some(AlignItems::Center),
            "stretch" => Some(AlignItems::Stretch),
            "baseline" => Some(AlignItems::Baseline),
        }),
        initial "auto",
        kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

    25, "flex-grow", FlexGrow -> flex_grow,
        grammar grammar!(parse_number => CssProperty::FlexGrow),
        initial "0",
        kinds [Number], editor control::FACTOR, damage LAYOUT;

    26, "flex-shrink", FlexShrink -> flex_shrink,
        grammar grammar!(parse_number => CssProperty::FlexShrink),
        initial "1",
        kinds [Number], editor control::FACTOR, damage LAYOUT;

    27, "flex-basis", FlexBasis -> flex_basis,
        grammar grammar!(parse_length_percentage_auto => CssProperty::FlexBasis),
        initial "auto",
        kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

    // 28 named the single `gap` longhand this table used to carry. `gap` is now
    // a shorthand over the two axis longhands below, so 28 stays retired.

    29, "align-content", AlignContent -> align_content,
        grammar keywords!(CssProperty::AlignContent {
            "flex-start" => AlignContent::FlexStart,
            "flex-end" => AlignContent::FlexEnd,
            "center" => AlignContent::Center,
            "space-between" => AlignContent::SpaceBetween,
            "space-around" => AlignContent::SpaceAround,
            "space-evenly" => AlignContent::SpaceEvenly,
            "stretch" => AlignContent::Stretch,
        }),
        initial "stretch",
        kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

    // `normal` computes to zero here, so the value an axis gap stores is one
    // nonnegative length and never a keyword layout would have to interpret.
    30, "row-gap", RowGap -> row_gap,
        grammar grammar!(parse_gap => CssProperty::RowGap),
        initial "normal",
        kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT;

    31, "column-gap", ColumnGap -> column_gap,
        grammar grammar!(parse_gap => CssProperty::ColumnGap),
        initial "normal",
        kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT;

    // Grid: 40-59.

    40, "grid-template-columns", GridTemplateColumns -> grid_template_columns,
        grammar grammar!(parse_track_list => CssProperty::GridTemplateColumns),
        initial "none",
        kinds [Keyword, TrackList], editor control::TEXT, damage LAYOUT;

    41, "grid-template-rows", GridTemplateRows -> grid_template_rows,
        grammar grammar!(parse_track_list => CssProperty::GridTemplateRows),
        initial "none",
        kinds [Keyword, TrackList], editor control::TEXT, damage LAYOUT;

    // A grid line pair has no canonical `UiStyleValue` payload yet. The initial
    // `auto` is what leaves an item to automatic placement; naming a line is
    // how an author opts out of it for that axis.
    42, "grid-column", GridColumn -> grid_column,
        grammar grammar!(parse_grid_line => CssProperty::GridColumn),
        initial "auto",
        kinds [], editor control::TEXT, damage LAYOUT;

    43, "grid-row", GridRow -> grid_row,
        grammar grammar!(parse_grid_line => CssProperty::GridRow),
        initial "auto",
        kinds [], editor control::TEXT, damage LAYOUT;

    // The tracks a grid creates for items placed outside its template. The
    // list cycles over those tracks, so `40px 80px` alternates, and the
    // initial `auto` is the same list with one entry rather than a keyword.
    // Text is the editor control for the same reason the templates use it:
    // the value is a track list, not one length or one keyword.
    44, "grid-auto-columns", GridAutoColumns -> grid_auto_columns,
        grammar grammar!(parse_auto_track_list => CssProperty::GridAutoColumns),
        initial "auto",
        kinds [TrackList], editor control::TEXT, damage LAYOUT;

    45, "grid-auto-rows", GridAutoRows -> grid_auto_rows,
        grammar grammar!(parse_auto_track_list => CssProperty::GridAutoRows),
        initial "auto",
        kinds [TrackList], editor control::TEXT, damage LAYOUT;

    // Which axis automatic placement fills first, and whether it backfills the
    // holes sparse packing leaves behind. The value is a closed set of
    // spellings rather than one identifier, so the row states the set the
    // grammar accepts instead of building it from identifiers.
    46, "grid-auto-flow", GridAutoFlow -> grid_auto_flow,
        grammar grammar!(parse_grid_auto_flow => CssProperty::GridAutoFlow,
            values ["row", "column", "dense", "row dense", "column dense"]),
        initial "row",
        kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

    // Sizing: 60-79.

    60, "width", Width -> width,
        grammar grammar!(parse_length_percentage_auto => CssProperty::Width),
        initial "auto",
        animate Length,
        kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

    61, "height", Height -> height,
        grammar grammar!(parse_length_percentage_auto => CssProperty::Height),
        initial "auto",
        animate Length,
        kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

    62, "min-width", MinWidth -> min_width,
        grammar grammar!(parse_length_percentage_auto => CssProperty::MinWidth),
        initial "auto",
        kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

    63, "min-height", MinHeight -> min_height,
        grammar grammar!(parse_length_percentage_auto => CssProperty::MinHeight),
        initial "auto",
        kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

    64, "max-width", MaxWidth -> max_width,
        grammar grammar!(parse_length_percentage_auto => CssProperty::MaxWidth),
        initial "auto",
        kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

    65, "max-height", MaxHeight -> max_height,
        grammar grammar!(parse_length_percentage_auto => CssProperty::MaxHeight),
        initial "auto",
        kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

    // Decides what the six sizing longhands above measure, so it damages
    // layout for the whole subtree the same way a size change does.
    66, "box-sizing", BoxSizing -> box_sizing,
        grammar keywords!(CssProperty::BoxSizing {
            "content-box" => BoxSizing::ContentBox,
            "border-box" => BoxSizing::BorderBox,
        }),
        initial "content-box",
        kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

    // `auto` is stored as no ratio rather than as a sentinel number, so the
    // layout mapping hands taffy the same `Option` the cascade produced. The
    // editor gets text because no number control spells both `auto` and the
    // two-number `16 / 9` form, and zero is not a ratio a spinner could floor.
    67, "aspect-ratio", AspectRatio -> aspect_ratio,
        grammar grammar!(parse_aspect_ratio => CssProperty::AspectRatio),
        initial "auto",
        kinds [Keyword, Number], editor control::TEXT, damage LAYOUT;

    // Inset: 80-89.

    80, "top", Top -> inset.top,
        grammar grammar!(parse_length_percentage_auto => CssProperty::Top),
        initial "auto",
        kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

    81, "right", Right -> inset.right,
        grammar grammar!(parse_length_percentage_auto => CssProperty::Right),
        initial "auto",
        kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

    82, "bottom", Bottom -> inset.bottom,
        grammar grammar!(parse_length_percentage_auto => CssProperty::Bottom),
        initial "auto",
        kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

    83, "left", Left -> inset.left,
        grammar grammar!(parse_length_percentage_auto => CssProperty::Left),
        initial "auto",
        kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

    // Margin: 90-99.

    90, "margin-top", MarginTop -> margin.top,
        grammar grammar!(parse_length_percentage_auto => CssProperty::MarginTop),
        initial "0px",
        kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

    91, "margin-right", MarginRight -> margin.right,
        grammar grammar!(parse_length_percentage_auto => CssProperty::MarginRight),
        initial "0px",
        kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

    92, "margin-bottom", MarginBottom -> margin.bottom,
        grammar grammar!(parse_length_percentage_auto => CssProperty::MarginBottom),
        initial "0px",
        kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

    93, "margin-left", MarginLeft -> margin.left,
        grammar grammar!(parse_length_percentage_auto => CssProperty::MarginLeft),
        initial "0px",
        kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

    // Padding: 100-109.

    100, "padding-top", PaddingTop -> padding.top,
        grammar grammar!(parse_length_percentage => CssProperty::PaddingTop),
        initial "0px",
        kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT;

    101, "padding-right", PaddingRight -> padding.right,
        grammar grammar!(parse_length_percentage => CssProperty::PaddingRight),
        initial "0px",
        kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT;

    102, "padding-bottom", PaddingBottom -> padding.bottom,
        grammar grammar!(parse_length_percentage => CssProperty::PaddingBottom),
        initial "0px",
        kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT;

    103, "padding-left", PaddingLeft -> padding.left,
        grammar grammar!(parse_length_percentage => CssProperty::PaddingLeft),
        initial "0px",
        kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT;

    // Border width: 110-119.

    110, "border-top-width", BorderTopWidth -> border_width.top,
        grammar grammar!(parse_length_percentage => CssProperty::BorderTopWidth),
        initial "0px",
        kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT | PAINT;

    111, "border-right-width", BorderRightWidth -> border_width.right,
        grammar grammar!(parse_length_percentage => CssProperty::BorderRightWidth),
        initial "0px",
        kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT | PAINT;

    112, "border-bottom-width", BorderBottomWidth -> border_width.bottom,
        grammar grammar!(parse_length_percentage => CssProperty::BorderBottomWidth),
        initial "0px",
        kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT | PAINT;

    113, "border-left-width", BorderLeftWidth -> border_width.left,
        grammar grammar!(parse_length_percentage => CssProperty::BorderLeftWidth),
        initial "0px",
        kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT | PAINT;

    // Border color: 120-129.

    120, "border-top-color", BorderTopColor -> border_color.top,
        grammar grammar!(parse_color => CssProperty::BorderTopColor),
        initial "black",
        animate Color,
        kinds [Color], editor control::COLOR, damage PAINT;

    121, "border-right-color", BorderRightColor -> border_color.right,
        grammar grammar!(parse_color => CssProperty::BorderRightColor),
        initial "black",
        animate Color,
        kinds [Color], editor control::COLOR, damage PAINT;

    122, "border-bottom-color", BorderBottomColor -> border_color.bottom,
        grammar grammar!(parse_color => CssProperty::BorderBottomColor),
        initial "black",
        animate Color,
        kinds [Color], editor control::COLOR, damage PAINT;

    123, "border-left-color", BorderLeftColor -> border_color.left,
        grammar grammar!(parse_color => CssProperty::BorderLeftColor),
        initial "black",
        animate Color,
        kinds [Color], editor control::COLOR, damage PAINT;

    // Border radius: 130-139.

    130, "border-top-left-radius", BorderTopLeftRadius -> border_radius.top_left,
        grammar grammar!(parse_length_percentage => CssProperty::BorderTopLeftRadius),
        initial "0px",
        animate Length,
        kinds [LengthPercentage], editor control::LENGTH, damage PAINT;

    131, "border-top-right-radius", BorderTopRightRadius -> border_radius.top_right,
        grammar grammar!(parse_length_percentage => CssProperty::BorderTopRightRadius),
        initial "0px",
        animate Length,
        kinds [LengthPercentage], editor control::LENGTH, damage PAINT;

    132, "border-bottom-right-radius", BorderBottomRightRadius -> border_radius.bottom_right,
        grammar grammar!(parse_length_percentage => CssProperty::BorderBottomRightRadius),
        initial "0px",
        animate Length,
        kinds [LengthPercentage], editor control::LENGTH, damage PAINT;

    133, "border-bottom-left-radius", BorderBottomLeftRadius -> border_radius.bottom_left,
        grammar grammar!(parse_length_percentage => CssProperty::BorderBottomLeftRadius),
        initial "0px",
        animate Length,
        kinds [LengthPercentage], editor control::LENGTH, damage PAINT;

    // Border image: 140-149.

    140, "border-image-source", BorderImageSource -> border_image.source,
        grammar grammar!(parse_background_image => CssProperty::BorderImageSource),
        initial "none",
        kinds [String], editor control::TEXT, damage PAINT;

    // Slice insets and the `fill` keyword are one authored value, and neither
    // an edge-inset quadruple nor its fill flag has a canonical payload yet.
    141, "border-image-slice", BorderImageSlice -> border_image.slice,
        grammar UiGrammar::new(|input| {
            parse_border_image_slice(input)
                .map(|(sides, fill)| CssProperty::BorderImageSlice(sides, fill))
        }),
        initial "100%",
        apply |style: &mut ComputedStyle, declaration: &CssProperty| {
            if let CssProperty::BorderImageSlice(sides, fill) = declaration {
                style.border_image.slice = Clone::clone(sides);
                style.border_image.fill = *fill;
            }
        },
        changed |old: &ComputedStyle, new: &ComputedStyle| {
            old.border_image.slice != new.border_image.slice
                || old.border_image.fill != new.border_image.fill
        },
        kinds [], editor control::TEXT, damage PAINT;

    142, "border-image-width", BorderImageWidth -> border_image.width,
        grammar grammar!(parse_border_image_width => CssProperty::BorderImageWidth),
        initial "auto",
        kinds [], editor control::TEXT, damage PAINT;

    // `stretch` is the only repeat mode this runtime paints, so the computed
    // style stores no value for it and a declaration changes nothing.
    143, "border-image-repeat", BorderImageRepeat -> border_image,
        grammar keywords!({ "stretch" => CssProperty::BorderImageRepeat }),
        initial "stretch",
        apply |_: &mut ComputedStyle, _: &CssProperty| {},
        changed |_: &ComputedStyle, _: &ComputedStyle| false,
        kinds [Keyword], editor control::KEYWORD, damage PAINT;

    // Background: 150-169.

    150, "background-color", BackgroundColor -> background_color,
        grammar grammar!(parse_color => CssProperty::BackgroundColor),
        initial "transparent",
        animate Color,
        kinds [Color], editor control::COLOR, damage PAINT;

    151, "background-image", BackgroundImage -> background_image,
        grammar grammar!(parse_background_image => CssProperty::BackgroundImage),
        initial "none",
        kinds [String], editor control::TEXT, damage PAINT;

    // Two axes of `auto | <length-percentage> | cover | contain` have no
    // canonical payload yet.
    152, "background-size", BackgroundSize -> background_size,
        grammar grammar!(parse_background_size => CssProperty::BackgroundSize),
        initial "auto",
        kinds [], editor control::TEXT, damage PAINT;

    153, "background-position", BackgroundPosition -> background_position,
        grammar grammar!(parse_background_position => CssProperty::BackgroundPosition),
        initial "0% 0%",
        kinds [Position2], editor control::TEXT, damage PAINT;

    // Two axes of repeat keywords have no canonical payload yet.
    154, "background-repeat", BackgroundRepeat -> background_repeat,
        grammar grammar!(parse_background_repeat => CssProperty::BackgroundRepeat),
        initial "repeat",
        kinds [], editor control::TEXT, damage PAINT;

    // Text and font: 170-189.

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
                style.font_size = match *value {
                    LengthPercentage::Px(px) => px,
                    LengthPercentage::Percent(percent) => style.font_size * percent / 100.0,
                };
            }
        },
        kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT | PAINT;

    173, "font-weight", FontWeight -> font_weight,
        grammar grammar!(parse_font_weight => CssProperty::FontWeight),
        initial "400",
        inherit yes,
        kinds [Number], editor control::FONT_WEIGHT, damage LAYOUT | PAINT;

    174, "line-height", LineHeight -> line_height,
        grammar grammar!(parse_line_height => CssProperty::LineHeight),
        initial "normal",
        inherit yes,
        kinds [Keyword, Number, LengthPercentage], editor control::TEXT,
        damage LAYOUT | PAINT;

    175, "text-align", TextAlign -> text_align,
        grammar keywords!(CssProperty::TextAlign {
            "left" => TextAlign::Left,
            "center" => TextAlign::Center,
            "right" => TextAlign::Right,
            "justify" => TextAlign::Justify,
        }),
        initial "left",
        inherit yes,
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
        grammar grammar!(parse_text_spacing => CssProperty::LetterSpacing),
        initial "normal",
        inherit yes,
        kinds [Keyword, LengthPercentage], editor control::TEXT, damage LAYOUT | PAINT;

    // Word spacing lands only on the word separators the shaper recognises, so
    // it widens the gaps between words without touching the words themselves.
    // It moves line breaks for the same reason tracking does.
    178, "word-spacing", WordSpacing -> word_spacing,
        grammar grammar!(parse_text_spacing => CssProperty::WordSpacing),
        initial "normal",
        inherit yes,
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
        grammar grammar!(parse_text_decoration_line => CssProperty::TextDecorationLine),
        initial "none",
        inherit yes,
        kinds [Keyword], editor control::TEXT, damage PAINT;

    183, "text-decoration-color", TextDecorationColor -> text_decoration_color,
        grammar grammar!(parse_text_decoration_color => CssProperty::TextDecorationColor),
        initial "currentcolor",
        inherit yes,
        kinds [Keyword, Color], editor control::COLOR, damage PAINT;

    // `auto` is the font's own thickness for the rule being drawn, so the
    // initial value follows the face the text shaped in.
    184, "text-decoration-thickness", TextDecorationThickness -> text_decoration_thickness,
        grammar grammar!(parse_text_decoration_thickness => CssProperty::TextDecorationThickness),
        initial "auto",
        inherit yes,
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
        inherit yes,
        kinds [Keyword], editor control::KEYWORD, damage PAINT;

    // The base direction is handed to the shaper, which reads it before it
    // breaks lines, so a change reshapes as well as repaints. `auto` names the
    // detection the shaper does from the text itself, which is what an
    // unauthored paragraph has always been laid out by.
    186, "direction", Direction -> direction,
        grammar keywords!(CssProperty::Direction {
            "auto" => Direction::Auto,
            "ltr" => Direction::Ltr,
            "rtl" => Direction::Rtl,
        }),
        initial "auto",
        inherit yes,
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
        grammar keywords!(CssProperty::FontStyle {
            "normal" => FontStyle::Normal,
            "italic" => FontStyle::Italic,
            "oblique" => FontStyle::Oblique,
        }),
        initial "normal",
        inherit yes,
        kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

    // Effects and animation: 190-209.

    // A transition on opacity is handed to the compositor; a cascade change
    // still repaints, because the paint cache bakes opacity into its
    // instances.
    190, "opacity", Opacity -> opacity,
        grammar grammar!(parse_number => CssProperty::Opacity),
        initial "1",
        animate Number,
        kinds [Number], editor control::UNIT, damage PAINT | COMPOSITE;

    191, "box-shadow", BoxShadow -> box_shadow,
        grammar grammar!(parse_box_shadow => CssProperty::BoxShadow),
        initial "none",
        kinds [ShadowList], editor control::TEXT, damage PAINT;

    // Declaring a transition changes nothing on screen by itself; the
    // transitions it starts damage whatever their own properties damage. A
    // list of (property, duration, easing) triples has no canonical payload
    // yet.
    192, "transition", Transition -> transition,
        grammar grammar!(parse_transition => CssProperty::Transition),
        initial "none",
        kinds [], editor control::TEXT, damage NONE;
}
