//! The longhands a canvas reads to say how its boxes stack and which of them
//! scroll: the ones a change of computed value restacks the canvas by.

use std::sync::LazyLock;

use acacia_ui_style::{ComputedStyle, UIPropertyDescriptor, descriptor_by_name};

/// Every longhand the stacking plan and the list of scrolling boxes read
/// from a computed style: what makes a box, a stacking context, a clip or a
/// transform, what sets the order boxes are walked in, what takes a box out
/// of the pointer's reach, and what places a box without a layout pass.
/// `content` is not among them: an element's own is always `normal`, and a
/// derived box restacks the canvas with any change to its style.
pub(crate) const STACKING_READS: [&str; 50] = [
    "display",
    "position",
    "float",
    "order",
    "z-index",
    "visibility",
    "opacity",
    "pointer-events",
    "-acacia-hit-test-alpha",
    "transform",
    "transform-origin",
    "translate",
    "scale",
    "rotate",
    "perspective",
    "perspective-origin",
    "backface-visibility",
    "filter",
    "backdrop-filter",
    "mask-image",
    "mix-blend-mode",
    "isolation",
    "clip-path",
    "-acacia-material",
    "overflow-x",
    "overflow-y",
    "border-top-left-radius",
    "border-top-right-radius",
    "border-bottom-right-radius",
    "border-bottom-left-radius",
    "border-top-width",
    "border-right-width",
    "border-bottom-width",
    "border-left-width",
    "border-top-style",
    "border-right-style",
    "border-bottom-style",
    "border-left-style",
    "padding-top",
    "padding-right",
    "padding-bottom",
    "padding-left",
    "top",
    "right",
    "bottom",
    "left",
    "font-size",
    "line-height",
    "scrollbar-width",
    "scrollbar-gutter",
];

static ROWS: LazyLock<Vec<&'static UIPropertyDescriptor>> = LazyLock::new(|| {
    STACKING_READS
        .iter()
        .map(|name| descriptor_by_name(name).expect("a longhand the stacking plan reads has a descriptor"))
        .collect()
});

/// Whether the stacking plan reads the longhand `row` describes.
pub(crate) fn reads(row: &UIPropertyDescriptor) -> bool {
    ROWS.iter().any(|read| read.id() == row.id())
}

/// Whether `old` and `new` differ in a longhand the stacking plan reads.
pub(crate) fn differ(old: &ComputedStyle, new: &ComputedStyle) -> bool {
    ROWS.iter().any(|row| row.changed(old, new))
}
