//! Box and stacking rows: identifiers 1-19.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_box_and_stacking {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        1, "display", Display -> display,
            grammar keywords!(CssProperty::Display {
                "block" => Display::Block,
                "flex" => Display::Flex,
                "grid" => Display::Grid,
                "inline" => Display::Inline,
                "inline-block" => Display::InlineBlock,
                "inline-flex" => Display::InlineFlex,
                "inline-grid" => Display::InlineGrid,
                "flow-root" => Display::FlowRoot,
                "contents" => Display::Contents,
                "list-item" => Display::ListItem,
                "table" => Display::Table,
                "inline-table" => Display::InlineTable,
                "table-header-group" => Display::TableHeaderGroup,
                "table-row-group" => Display::TableRowGroup,
                "table-footer-group" => Display::TableFooterGroup,
                "table-row" => Display::TableRow,
                "table-cell" => Display::TableCell,
                "none" => Display::None,
            }),
            initial "inline",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        2, "position", Position -> position,
            grammar keywords!(CssProperty::Position {
                "static" => Position::Static,
                "relative" => Position::Relative,
                "absolute" => Position::Absolute,
                "fixed" => Position::Fixed,
                "sticky" => Position::Sticky,
            }),
            initial "static",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        // 3 named the single `overflow` longhand this table used to carry.
        // `overflow` is now a shorthand over the two axis longhands below, so
        // 3 stays retired.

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

        // Hit testing reads this live, so a change rebuilds nothing. Not
        // inherited: the value answers for the box and for what it contains at
        // once, and hit testing carries that answer down, so `none` puts a
        // whole subtree out of reach and `box-none` is the overlay that lets
        // its children be reached through it.
        5, "pointer-events", PointerEvents -> pointer_events,
            grammar keywords!(CssProperty::PointerEvents {
                "auto" => PointerEvents::Auto,
                "none" => PointerEvents::None,
                "box-only" => PointerEvents::BoxOnly,
                "box-none" => PointerEvents::BoxNone,
            }),
            initial "auto",
            kinds [Keyword], editor control::KEYWORD, damage NONE;

        // The pointer reads this live, so a change rebuilds nothing. `auto` is
        // the initial value because an element that says nothing about the
        // pointer states no preference; `default` is the deliberate arrow, and
        // says so inside an ancestor that asked for another shape. A picture
        // names its keyword fallback too, so the published values are still
        // the whole set of shapes a typed write can state.
        6, "cursor", Cursor -> cursor,
            grammar grammar!(parse_cursor => CssProperty::Cursor, values [
                "auto", "default", "pointer", "text", "crosshair", "move", "grab",
                "grabbing", "not-allowed", "wait", "progress", "help", "ew-resize",
                "ns-resize", "nesw-resize", "nwse-resize", "col-resize", "row-resize",
                "none",
            ]),
            initial "auto",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage NONE;

        7, "z-index", ZIndex -> z_index,
            grammar grammar!(parse_z_index => CssProperty::ZIndex, values ["auto"]),
            initial "auto",
            animate Number with (
                |style| match style.z_index {
                    ZIndex::Integer(value) => Some(::acacia_value::Value::from_f32(value as f32)),
                    ZIndex::Auto => None,
                },
                |style, value| {
                    if let ::acacia_value::Value::Float(v) = value {
                        style.z_index = ZIndex::Integer(v.round() as i32);
                    }
                }
            ),
            kinds [Keyword, Integer], editor control::INTEGER, damage PAINT;

        // What the box does with the content that overflows it, per axis. The
        // two are read as a pair: `ComputedStyle::overflow` applies the CSS
        // rule that turns a `visible` axis beside a contained one into `auto`,
        // so clipping, scroll extents, wheel routing and hit testing all come
        // from the same answer. `overflow` is the shorthand over both.
        8, "overflow-x", OverflowX -> overflow_x,
            grammar grammar!(parse_overflow => CssProperty::OverflowX,
                values ["visible", "hidden", "clip", "scroll", "auto"]),
            initial "visible",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        9, "overflow-y", OverflowY -> overflow_y,
            grammar grammar!(parse_overflow => CssProperty::OverflowY,
                values ["visible", "hidden", "clip", "scroll", "auto"]),
            initial "visible",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        // What a `@container` rule may ask this box about. The box a query
        // reads is measured where every box is, so a box that becomes a query
        // container is laid out again to be measured at all.
        10, "container-type", ContainerType -> container_type,
            grammar grammar!(parse_container_type => CssProperty::ContainerType,
                values ["normal", "inline-size", "size"]),
            initial "normal",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

        // The name a `@container` rule may call this box by. Naming a box
        // moves nothing on screen: it decides which boxes a query written
        // under it reads, which the elements under it are restyled for.
        11, "container-name", ContainerName -> container_name,
            grammar grammar!(parse_container_name => CssProperty::ContainerName, values ["none"]),
            initial "none",
            kinds [Keyword, String], editor control::TEXT, damage NONE;

        // Which gestures a pointer may drive here. Gesture arbitration reads
        // this live when a gesture starts, so a change rebuilds nothing. The
        // value is a closed set of spellings rather than one identifier, so
        // the row states the set the grammar accepts.
        12, "touch-action", TouchAction -> touch_action,
            grammar grammar!(parse_touch_action => CssProperty::TouchAction,
                values ["auto", "none", "manipulation", "pan-x", "pan-y", "pinch-zoom",
                    "pan-x pan-y", "pan-x pinch-zoom", "pan-y pinch-zoom",
                    "pan-x pan-y pinch-zoom"]),
            initial "auto",
            kinds [Keyword], editor control::KEYWORD, damage NONE;

        // What a pointer may select here. Routing reads this live when a press
        // lands, so a change rebuilds nothing. Inherited, so refusing selection
        // over a panel refuses it over everything the panel holds.
        13, "user-select", UserSelect -> user_select,
            grammar keywords!(CssProperty::UserSelect {
                "auto" => UserSelect::Auto,
                "none" => UserSelect::None,
                "text" => UserSelect::Text,
                "all" => UserSelect::All,
            }),
            initial "auto",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage NONE;

        // Whether a scroll this box has no more room for carries on to the
        // boxes that hold it. Routing reads this live when a wheel or a pan is
        // routed, so a change rebuilds nothing. Not inherited: the value is
        // asked of the scroll container the scroll reached, and every box in
        // the chain is asked for itself.
        14, "overscroll-behavior-x", OverscrollBehaviorX -> overscroll_behavior_x,
            grammar grammar!(parse_overscroll => CssProperty::OverscrollBehaviorX,
                values ["auto", "contain", "none"]),
            initial "auto",
            kinds [Keyword], editor control::KEYWORD, damage NONE;

        15, "overscroll-behavior-y", OverscrollBehaviorY -> overscroll_behavior_y,
            grammar grammar!(parse_overscroll => CssProperty::OverscrollBehaviorY,
                values ["auto", "contain", "none"]),
            initial "auto",
            kinds [Keyword], editor control::KEYWORD, damage NONE;

        // When a box that scrolls draws a scrollbar for an axis. The bars are
        // drawn over the box's own edge rather than given room of their own,
        // so a change repaints and lays nothing out again. Inherited, like the
        // `scrollbar-*` properties CSS already has, so one answer at the top
        // of a screen covers every list beneath it.
        16, "scrollbar-visibility", ScrollbarVisibility -> scrollbar_visibility,
            grammar keywords!(CssProperty::ScrollbarVisibility {
                "auto" => ScrollbarVisibility::Auto,
                "always" => ScrollbarVisibility::Always,
                "hidden" => ScrollbarVisibility::Hidden,
            }),
            initial "auto",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        17, "appearance", Appearance -> appearance,
            grammar keywords!(CssProperty::Appearance {
                "auto" => Appearance::Auto,
                "none" => Appearance::None,
            }),
            initial "auto",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        18, "float", Float -> float,
            grammar keywords!(CssProperty::Float {
                "none" => Float::None,
                "left" => Float::Left,
                "right" => Float::Right,
            }),
            initial "none",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        19, "clear", Clear -> clear,
            grammar keywords!(CssProperty::Clear {
                "none" => Clear::None,
                "left" => Clear::Left,
                "right" => Clear::Right,
                "both" => Clear::Both,
            }),
            initial "none",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        }
    };
}
