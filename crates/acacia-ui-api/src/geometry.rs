//! Logical-coordinate geometry results. All coordinates are logical window
//! units; nothing here carries physical pixels or a device scale factor.

use crate::abi::UIExtent;
use crate::option::UIOptionElementId;

crate::abi_record! {
    /// An element's box in logical window coordinates.
    pub struct UIElementRect {
        /// Window the box belongs to.
        pub window: u64,
        /// Left edge.
        pub x: f32,
        /// Top edge.
        pub y: f32,
        /// Width; never negative.
        pub width: UIExtent,
        /// Height; never negative.
        pub height: UIExtent,
    }
}

impl UIElementRect {
    /// An empty box at the origin of `window`.
    pub const fn empty(window: u64) -> Self {
        Self {
            window,
            x: 0.0,
            y: 0.0,
            width: UIExtent::ZERO,
            height: UIExtent::ZERO,
        }
    }
}

crate::abi_record! {
    /// The element under a point, with the point in both coordinate spaces.
    pub struct UIPresentationHit {
        /// Window the point was tested in.
        pub window: u64,
        /// Element under the point, absent when nothing was hit.
        pub element: UIOptionElementId,
        /// Tested point, horizontal, in logical window coordinates.
        pub window_x: f32,
        /// Tested point, vertical, in logical window coordinates.
        pub window_y: f32,
        /// Tested point, horizontal, relative to the hit element's box.
        pub local_x: f32,
        /// Tested point, vertical, relative to the hit element's box.
        pub local_y: f32,
    }
}
