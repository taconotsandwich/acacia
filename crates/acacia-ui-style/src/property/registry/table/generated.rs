//! Generated content rows: identifiers 220-229.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_generated {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // A derived box exists because its `content` says so and holds what
        // that value resolves to, so a changed `content` is a different box:
        // it is measured again and drawn again. It does not inherit -- a box
        // is derived by the rule that named the slot, never by the one that
        // named the owner -- and it is not animatable, because there is
        // nothing between one text and another to be part way through.
        220, "content", Content -> content,
            grammar grammar!(parse_content => CssProperty::Content),
            initial "normal",
            kinds [String], editor control::TEXT, damage LAYOUT | PAINT;

        }
    };
}
