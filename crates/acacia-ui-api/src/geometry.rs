//! Logical-coordinate geometry results. All coordinates are logical window
//! units; nothing here carries physical pixels or a device scale factor.

use crate::abi::UiExtent;
use crate::option::UiOptionElementId;

crate::abi_record! {
    /// An element's box in logical window coordinates.
    pub struct UiElementRect {
        /// Window the box belongs to.
        pub window: u64,
        /// Left edge.
        pub x: f32,
        /// Top edge.
        pub y: f32,
        /// Width; never negative.
        pub width: UiExtent,
        /// Height; never negative.
        pub height: UiExtent,
    }
}

impl UiElementRect {
    /// An empty box at the origin of `window`.
    pub const fn empty(window: u64) -> Self {
        Self {
            window,
            x: 0.0,
            y: 0.0,
            width: UiExtent::ZERO,
            height: UiExtent::ZERO,
        }
    }
}

crate::abi_record! {
    /// The element under a point, with the point in both coordinate spaces.
    pub struct UiHitTestResult {
        /// Window the point was tested in.
        pub window: u64,
        /// Element under the point, absent when nothing was hit.
        pub element: UiOptionElementId,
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
