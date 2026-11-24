//! A script's draw list: the items one `<ui-draw>` element paints, replaced
//! whole by one command and kept until the next replaces them.

use crate::arena::{UiSliceRef, UiStringRef};
use crate::ids::{UiCommandId, UiElementId};
use crate::style::UiFillRule;

crate::abi_enum! {
    /// What one draw list item paints.
    pub enum UiDrawKind {
        /// An SVG path, filled and then stroked.
        Path = 0,
        /// A rectangle, filled and then stroked.
        Rect = 1,
        /// A run of text in the fill colour.
        Text = 2,
    }
}

crate::abi_record! {
    /// One item of a draw list, in the element's own pixels from the top left
    /// of its border box. Colours are straight-alpha sRGB, as a style colour is.
    pub struct UiDrawRecord {
        /// What the item paints.
        pub kind: UiDrawKind,
        /// How a path decides its inside. Read by paths only.
        pub fill_rule: UiFillRule,
        /// Left, top, width and height. A path is offset by the left and top
        /// and reads no size; text starts its first line at the left and top
        /// and wraps at the width when it is positive.
        pub bounds: [f32; 4],
        /// The colour inside a path or rectangle, and the colour of text.
        pub fill: [f32; 4],
        /// The colour of a path's or rectangle's stroke.
        pub stroke: [f32; 4],
        /// The stroke's width; zero strokes nothing.
        pub stroke_width: f32,
        /// The size text is set in.
        pub font_size: f32,
        /// A path's SVG path data, or the text of a text item.
        pub data: UiStringRef,
    }
}

crate::abi_record! {
    /// A command replacing everything one `<ui-draw>` element paints.
    pub struct UiCommandDrawList {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Element the command addresses.
        pub element: UiElementId,
        /// The new items in the owning message arena. Shapes paint in this
        /// order, and text paints over them.
        pub records: UiSliceRef<UiDrawRecord>,
    }
}
