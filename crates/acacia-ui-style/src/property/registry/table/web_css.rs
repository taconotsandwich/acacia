//! CSS web-name additions in identifiers 410-419.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_web_css {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // The glyph fill colour, separate from `color` so `currentcolor` in
        // stroke, decoration and shadow continues to follow `color`.
        410, "-webkit-text-fill-color", TextFillColor -> text_fill_color,
            grammar grammar!(parse_color_or_current => CssProperty::TextFillColor,
                values ["currentcolor"]),
            initial "currentcolor",
            inherit yes,
            animate Color with (
                |style| $crate::animation::color_or_current_read(style.text_fill_color, style.color),
                |style, value| {
                    $crate::animation::color_or_current_write(&mut style.text_fill_color, style.color, value);
                }
            ),
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        // Grid line edge longhands; `grid-row`, `grid-column` and `grid-area`
        // expand into these four edges before the cascade.
        411, "grid-row-start", GridRowStart -> grid_row_placement.start,
            grammar grammar!(parse_grid_line_value => CssProperty::GridRowStart),
            initial "auto",
            apply |style, declaration| {
                if let CssProperty::GridRowStart(value) = declaration {
                    apply_grid_edge(value, &mut style.grid_row_placement.start, &mut style.grid_row.start);
                }
            },
            changed |old, new| old.grid_row_placement.start != new.grid_row_placement.start,
            read |style| CssProperty::GridRowStart(style.grid_row_placement.start.clone()),
            kinds [], editor control::TEXT, damage LAYOUT;

        412, "grid-row-end", GridRowEnd -> grid_row_placement.end,
            grammar grammar!(parse_grid_line_value => CssProperty::GridRowEnd),
            initial "auto",
            apply |style, declaration| {
                if let CssProperty::GridRowEnd(value) = declaration {
                    apply_grid_edge(value, &mut style.grid_row_placement.end, &mut style.grid_row.end);
                }
            },
            changed |old, new| old.grid_row_placement.end != new.grid_row_placement.end,
            read |style| CssProperty::GridRowEnd(style.grid_row_placement.end.clone()),
            kinds [], editor control::TEXT, damage LAYOUT;

        413, "grid-column-start", GridColumnStart -> grid_column_placement.start,
            grammar grammar!(parse_grid_line_value => CssProperty::GridColumnStart),
            initial "auto",
            apply |style, declaration| {
                if let CssProperty::GridColumnStart(value) = declaration {
                    apply_grid_edge(value, &mut style.grid_column_placement.start, &mut style.grid_column.start);
                }
            },
            changed |old, new| old.grid_column_placement.start != new.grid_column_placement.start,
            read |style| CssProperty::GridColumnStart(style.grid_column_placement.start.clone()),
            kinds [], editor control::TEXT, damage LAYOUT;

        414, "grid-column-end", GridColumnEnd -> grid_column_placement.end,
            grammar grammar!(parse_grid_line_value => CssProperty::GridColumnEnd),
            initial "auto",
            apply |style, declaration| {
                if let CssProperty::GridColumnEnd(value) = declaration {
                    apply_grid_edge(value, &mut style.grid_column_placement.end, &mut style.grid_column.end);
                }
            },
            changed |old, new| old.grid_column_placement.end != new.grid_column_placement.end,
            read |style| CssProperty::GridColumnEnd(style.grid_column_placement.end.clone()),
            kinds [], editor control::TEXT, damage LAYOUT;

        }
    };
}

pub(super) fn apply_grid_edge(value: &crate::GridEdge, spec: &mut crate::GridEdge, legacy: &mut Option<i16>) {
    *legacy = value.as_numeric_line();
    *spec = value.clone();
}
