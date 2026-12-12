//! Table layout and border rows: identifiers 570-589.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_table_layout {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        570, "table-layout", TableLayout -> table_layout,
            grammar keywords!(CssProperty::TableLayout {
                "auto" => TableLayout::Auto,
                "fixed" => TableLayout::Fixed,
            }),
            initial "auto",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        571, "border-collapse", BorderCollapse -> border_collapse,
            grammar keywords!(CssProperty::BorderCollapse {
                "separate" => BorderCollapse::Separate,
                "collapse" => BorderCollapse::Collapse,
            }),
            initial "separate",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        572, "border-spacing", BorderSpacing -> border_spacing,
            grammar grammar!(parse_border_spacing => CssProperty::BorderSpacing),
            initial "0px",
            inherit yes,
            animate Vector,
            kinds [Position2], editor control::TEXT, damage LAYOUT | PAINT;

        573, "caption-side", CaptionSide -> caption_side,
            grammar keywords!(CssProperty::CaptionSide {
                "top" => CaptionSide::Top,
                "bottom" => CaptionSide::Bottom,
            }),
            initial "top",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        574, "empty-cells", EmptyCells -> empty_cells,
            grammar keywords!(CssProperty::EmptyCells {
                "show" => EmptyCells::Show,
                "hide" => EmptyCells::Hide,
            }),
            initial "show",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        }
    };
}
