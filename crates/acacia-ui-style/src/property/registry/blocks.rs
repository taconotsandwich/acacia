//! The reserved ranges of the property identifier space.
//!
//! Style longhands and element state share one identifier space. It is cut
//! into blocks by concern, each wider than what it holds today, so a new
//! property takes a spare number in its own block and two concerns that grow
//! at the same time never reach for the same number. A block is never moved,
//! narrowed or handed to another concern.

/// One reserved range of property identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UIPropertyBlock {
    /// Lowest identifier of the range.
    pub first: u32,
    /// Highest identifier of the range.
    pub last: u32,
    /// What the properties of the range are about.
    pub concern: &'static str,
}

impl UIPropertyBlock {
    /// Whether `id` lies in this range.
    pub const fn holds(&self, id: u32) -> bool {
        self.first <= id && id <= self.last
    }

    /// The block `id` lies in, when it lies in one.
    pub fn of(id: u32) -> Option<&'static Self> {
        UI_PROPERTY_BLOCKS.iter().find(|block| block.holds(id))
    }
}

const fn block(first: u32, last: u32, concern: &'static str) -> UIPropertyBlock {
    UIPropertyBlock { first, last, concern }
}

/// Every reserved range, in identifier order.
///
/// Longhands sit below 1000, one block per group module under `table/`.
/// Element state sits in 1000 to 1099, declared in `acacia_ui_api`.
pub const UI_PROPERTY_BLOCKS: &[UIPropertyBlock] = &[
    block(1, 19, "box and stacking"),
    block(20, 39, "flex"),
    block(40, 59, "grid"),
    block(60, 79, "sizing"),
    block(80, 89, "inset"),
    block(90, 99, "margin"),
    block(100, 109, "padding"),
    block(110, 119, "border width"),
    block(120, 129, "border color"),
    block(130, 139, "border radius"),
    block(140, 149, "border image"),
    block(150, 169, "background"),
    block(170, 189, "text and font"),
    block(190, 209, "effects and animation"),
    block(210, 219, "image presentation"),
    block(220, 229, "generated content"),
    block(230, 239, "transform"),
    block(240, 249, "outline"),
    block(250, 259, "clip"),
    block(260, 269, "mask"),
    block(270, 279, "filter"),
    block(280, 319, "scrollbar"),
    block(320, 339, "layer effects and blending"),
    block(340, 359, "paint sources and drawing"),
    block(360, 379, "text paint and fitting"),
    block(380, 399, "event delivery and scroll motion"),
    block(400, 419, "element query"),
    block(420, 439, "canvas and cursor"),
    block(440, 459, "3D transform and hit shape"),
    block(460, 499, "retired (460..=499)"),
    block(500, 509, "border style"),
    block(510, 529, "typography and inline layout"),
    block(530, 549, "box decoration and accent"),
    block(550, 569, "scroll padding and scroll margin"),
    block(570, 589, "table layout and borders"),
    block(1000, 1029, "element state"),
    block(1030, 1039, "layer effect state"),
    block(1040, 1049, "paint source state"),
    block(1050, 1059, "text state"),
    block(1060, 1069, "event and scroll state"),
    block(1070, 1079, "query state"),
    block(1080, 1089, "canvas state"),
    block(1090, 1099, "3D transform state"),
];
