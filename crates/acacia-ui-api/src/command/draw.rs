//! A script's draw list: the items one `<canvas>` element paints, replaced
//! whole by one command and kept until the next replaces them.

use crate::arena::{UISliceRef, UIStringRef};
use crate::ids::{UICommandId, UIElementId};
use crate::style::UIFillRule;

crate::abi_enum! {
    /// What one draw list item paints.
    pub enum UIDrawKind {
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
    pub struct UIDrawRecord {
        /// What the item paints.
        pub kind: UIDrawKind,
        /// How a path decides its inside. Read by paths only.
        pub fill_rule: UIFillRule,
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
        pub data: UIStringRef,
    }
}

crate::abi_record! {
    /// A command replacing everything one `<canvas>` element paints.
    pub struct UICommandDrawList {
        /// Identity of this command.
        pub command: UICommandId,
        /// Element the command addresses.
        pub element: UIElementId,
        /// The new items in the owning message arena. Shapes paint in this
        /// order, and text paints over them.
        pub records: UISliceRef<UIDrawRecord>,
    }
}
