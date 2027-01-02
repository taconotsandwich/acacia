//! Logical-coordinate geometry results. All coordinates are logical window
//! units; nothing here carries physical pixels or a device scale factor.

/// A non-negative finite extent in logical window coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct UIExtent(f32);

impl UIExtent {
    /// Zero logical pixels.
    pub const ZERO: Self = Self(0.0);

    /// Construct a validated non-negative finite extent.
    pub const fn new(value: f32) -> Option<Self> {
        if value.is_finite() && value >= 0.0 {
            Some(Self(value))
        } else {
            None
        }
    }

    /// Raw logical pixel value.
    pub const fn get(self) -> f32 {
        self.0
    }
}

/// A DOM element's bounding rectangle in logical window coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct DomRect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width; never negative.
    pub width: f32,
    /// Height; never negative.
    pub height: f32,
}

impl DomRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }
}

impl DomRect {
    /// Top edge (`y`).
    pub const fn top(&self) -> f32 {
        self.y
    }

    /// Right edge (`x + width`).
    pub const fn right(&self) -> f32 {
        self.x + self.width
    }

    /// Bottom edge (`y + height`).
    pub const fn bottom(&self) -> f32 {
        self.y + self.height
    }

    /// Left edge (`x`).
    pub const fn left(&self) -> f32 {
        self.x
    }
}

/// An element's box in logical window coordinates (engine internal helper).
#[derive(Clone, Copy, Debug, PartialEq)]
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

/// The element under a point, with the point in both coordinate spaces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIPresentationHit {
    /// Window the point was tested in.
    pub window: u64,
    /// Element entity wire bits under the point, zero when nothing was hit.
    pub element: u64,
    /// Tested point, horizontal, in logical window coordinates.
    pub window_x: f32,
    /// Tested point, vertical, in logical window coordinates.
    pub window_y: f32,
    /// Tested point, horizontal, relative to the hit element's box.
    pub local_x: f32,
    /// Tested point, vertical, relative to the hit element's box.
    pub local_y: f32,
}
