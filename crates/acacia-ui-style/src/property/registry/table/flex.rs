//! Flex rows: identifiers 20-39.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_flex {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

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
            grammar grammar!(
                parse_length_percentage_auto => CssProperty::FlexBasis,
                values ["auto"]
            ),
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

        // Where a flex or grid item sits among its siblings. It moves the box
        // in the one visual order layout, paint and hit testing share, and
        // leaves the document in the order it was authored in, so a query, a
        // structural selector and serialization all still read source order.
        // A box whose container lays neither flex nor grid items out keeps its
        // source position, as CSS defines the property.
        32, "order", Order -> order,
            grammar grammar!(parse_integer => CssProperty::Order),
            initial "0",
            kinds [Integer], editor control::INTEGER, damage LAYOUT | PAINT;

        }
    };
}
