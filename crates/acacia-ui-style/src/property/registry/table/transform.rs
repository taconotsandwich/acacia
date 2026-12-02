//! Transform rows: identifiers 230-239.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_transform {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // A transform never moves a box in the layout tree: the box is laid
        // out where its ancestors put it and the whole subtree is mapped
        // afterwards, so a changed transform costs a repaint and no relayout.
        // It does not inherit -- the subtree is mapped by its ancestor's
        // matrix, which is a different thing from every descendant carrying a
        // copy of it -- and it interpolates pairwise over matching operations
        // or by matrix decomposition when the operation lists differ.
        230, "transform", Transform -> transform,
            grammar grammar!(parse_transform => CssProperty::Transform),
            initial "none",
            animate Transform,
            kinds [TransformList], editor control::TEXT, damage PAINT;

        // The point every one of a box's transforms happens about. Percentages
        // are of the box's own border box, so the point is only known once the
        // box has been laid out; the value stored here is the fraction, not
        // the point.
        231, "transform-origin", TransformOrigin -> transform_origin,
            grammar grammar!(parse_transform_origin => CssProperty::TransformOrigin),
            initial "50% 50%",
            animate Vector,
            kinds [Position2], editor control::TEXT, damage PAINT;

        // `translate`, `rotate` and `scale` are the three operations
        // `transform` writes as a list, each as a property of its own so a
        // rule can set one without restating the others. They compose ahead of
        // the list, in the order CSS states them: translate, rotate, scale.
        232, "translate", Translate -> translate,
            grammar grammar!(parse_translate => CssProperty::Translate),
            initial "none",
            animate Vector,
            kinds [Position2], editor control::TEXT, damage PAINT;

        233, "scale", Scale -> scale,
            grammar grammar!(parse_scale => CssProperty::Scale),
            initial "none",
            animate Vector,
            kinds [Number], editor control::TEXT, damage PAINT;

        234, "rotate", Rotate -> rotate,
            grammar grammar!(parse_rotate => CssProperty::Rotate),
            initial "none",
            animate Number,
            kinds [Angle], editor control::TEXT, damage PAINT;

        }
    };
}
