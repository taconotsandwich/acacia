//! Clip rows: identifiers 250-259.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_clip {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // A clip path cuts ink and nothing else: the box keeps the room it was
        // given, its descendants keep the positions they were laid out at, and
        // only what reaches the screen changes. That is why this damages paint
        // alone even though it decides what the pointer can reach.
        250, "clip-path", ClipPath -> clip_path,
            grammar grammar!(parse_clip_path => CssProperty::ClipPath),
            initial "none",
            animate ClipPath,
            kinds [ClipPath], editor control::TEXT, damage PAINT;

        }
    };
}
