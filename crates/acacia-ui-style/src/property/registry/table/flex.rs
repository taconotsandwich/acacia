//! Flex rows: identifiers 20-39.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_flex {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        20, "flex-direction", FlexDirection -> flex_direction,
            grammar grammar!(parse_flex_direction => CssProperty::FlexDirection,
                values ["row", "column", "row-reverse", "column-reverse"]),
            initial "row",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

        21, "flex-wrap", FlexWrap -> flex_wrap,
            grammar grammar!(parse_flex_wrap => CssProperty::FlexWrap,
                values ["nowrap", "wrap", "wrap-reverse"]),
            initial "nowrap",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

        22, "justify-content", JustifyContent -> justify_content,
            grammar grammar!(parse_justify_content => CssProperty::JustifyContent,
                values [
                    "flex-start", "flex-end", "center", "space-between", "space-around", "space-evenly",
                    "normal", "start", "end", "stretch", "left", "right"
                ]),
            initial "flex-start",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

        23, "align-items", AlignItems -> align_items,
            grammar grammar!(parse_align_items_with_auto => CssProperty::AlignItems,
                values [
                    "auto", "flex-start", "flex-end", "center", "stretch", "baseline",
                    "first baseline", "last baseline",
                    "normal", "start", "end", "self-start", "self-end", "left", "right"
                ]),
            initial "stretch",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

        // `auto` defers to the parent's `align-items`, so it is stored as no value
        // of its own rather than as a copy of the parent's.
        24, "align-self", AlignSelf -> align_self,
            grammar grammar!(parse_align_self => CssProperty::AlignSelf,
                values [
                    "auto", "flex-start", "flex-end", "center", "stretch", "baseline",
                    "first baseline", "last baseline",
                    "normal", "start", "end", "self-start", "self-end", "left", "right"
                ]),
            initial "auto",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

        25, "flex-grow", FlexGrow -> flex_grow,
            grammar grammar!(parse_number => CssProperty::FlexGrow),
            initial "0",
            animate Number,
            kinds [Number], editor control::FACTOR, damage LAYOUT;

        26, "flex-shrink", FlexShrink -> flex_shrink,
            grammar grammar!(parse_number => CssProperty::FlexShrink),
            initial "1",
            animate Number,
            kinds [Number], editor control::FACTOR, damage LAYOUT;

        27, "flex-basis", FlexBasis -> flex_basis,
            grammar grammar!(
                parse_flex_basis => CssProperty::FlexBasis,
                values ["auto", "content", "min-content", "max-content", "fit-content", "stretch"]
            ),
            initial "auto",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

        // 28 named the single `gap` longhand this table used to carry. `gap` is now
        // a shorthand over the two axis longhands below, so 28 stays retired.

        29, "align-content", AlignContent -> align_content,
            grammar grammar!(parse_align_content => CssProperty::AlignContent,
                values [
                    "flex-start", "flex-end", "center", "space-between",
                    "space-around", "space-evenly", "stretch", "normal", "start", "end"
                ]),
            initial "normal",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

        // `normal` computes to zero here, so the value an axis gap stores is one
        // nonnegative length and never a keyword layout would have to interpret.
        30, "row-gap", RowGap -> row_gap,
            grammar grammar!(parse_gap => CssProperty::RowGap),
            initial "normal",
            animate Length,
            kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT;

        31, "column-gap", ColumnGap -> column_gap,
            grammar grammar!(parse_gap => CssProperty::ColumnGap),
            initial "normal",
            animate Length,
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
            animate Number,
            kinds [Integer], editor control::INTEGER, damage LAYOUT | PAINT;

        33, "justify-items", JustifyItems -> justify_items,
            grammar grammar!(parse_align_items => CssProperty::JustifyItems,
                values [
                    "flex-start", "flex-end", "center", "stretch", "baseline",
                    "first baseline", "last baseline",
                    "normal", "start", "end", "self-start", "self-end", "left", "right"
                ]),
            initial "normal",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

        34, "justify-self", JustifySelf -> justify_self,
            grammar grammar!(parse_align_self => CssProperty::JustifySelf,
                values [
                    "auto", "flex-start", "flex-end", "center", "stretch", "baseline",
                    "first baseline", "last baseline",
                    "normal", "start", "end", "self-start", "self-end", "left", "right"
                ]),
            initial "auto",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

        }
    };
}
