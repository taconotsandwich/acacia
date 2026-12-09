//! Web markup compatibility rows: identifiers 400-403.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_web_markup {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // What paints the stroke of a drawn path: `none` until a stroke is
        // given, inheriting like `fill` so a group can share one colour.
        400, "stroke", Stroke -> stroke,
            grammar grammar!(parse_svg_paint => CssProperty::Stroke,
                values ["none", "currentcolor"]),
            initial "none",
            inherit yes,
            animate Color with (
                |style| $crate::animation::svg_paint_read(style.stroke, style.color),
                |style, value| {
                    $crate::animation::svg_paint_write(&mut style.stroke, style.color, value);
                }
            ),
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        // Intrinsic block-size fallback (`auto <length> | <length> | none`).
        401, "contain-intrinsic-block-size", ContainIntrinsicBlockSize -> contain_intrinsic_block_size,
            grammar grammar!(parse_contain_intrinsic_block_size => CssProperty::ContainIntrinsicBlockSize,
                values ["none"]),
            initial "none",
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

        }
    };
}
