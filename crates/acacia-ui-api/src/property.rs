//! Property identifiers the UI itself assigns.
//!
//! One identifier space names everything about an element that can be read,
//! written, bound, or reported as changed. Style longhands occupy the low
//! blocks and are assigned by the style registry; the identifiers here name
//! element state, which no stylesheet declares.

use crate::ids::UiPropertyId;

/// Element state: identifiers 1000 to 1099.
impl UiPropertyId {
    /// The element's text content.
    pub const TEXT: Self = Self::new(1000);
    /// The value a control holds.
    pub const VALUE: Self = Self::new(1001);
    /// The position of the selected item.
    pub const SELECTED_INDEX: Self = Self::new(1002);
    /// The keys of every selected item.
    pub const SELECTED_KEYS: Self = Self::new(1003);
}
