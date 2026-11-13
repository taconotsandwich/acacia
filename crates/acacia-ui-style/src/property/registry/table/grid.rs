//! Grid rows: identifiers 40-59.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_grid {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        40, "grid-template-columns", GridTemplateColumns -> grid_template_columns,
            grammar grammar!(parse_track_list => CssProperty::GridTemplateColumns, values ["none"]),
            initial "none",
            kinds [Keyword, TrackList], editor control::TEXT, damage LAYOUT;

        41, "grid-template-rows", GridTemplateRows -> grid_template_rows,
            grammar grammar!(parse_track_list => CssProperty::GridTemplateRows, values ["none"]),
            initial "none",
            kinds [Keyword, TrackList], editor control::TEXT, damage LAYOUT;

        // A grid line pair has no canonical `UiPropertyValue` payload yet. The initial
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

        }
    };
}
