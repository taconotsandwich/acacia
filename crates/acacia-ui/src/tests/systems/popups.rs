// -----------------------------------------------------------------------
// Popups against a real canvas.
//
// The placement arithmetic is covered where it lives. What is covered here is
// the projection: that the box a popup is drawn in, hit in, and read back as
// is one box; that it is over and outside what it was written among; that it
// takes no space where it was written; and that it is still part of the
// document that holds it, so a subtree taken away takes its popups with it.
// -----------------------------------------------------------------------

use acacia_ui_api::{
    UiLengthPercentage, UiLengthPercentageUnit, UiPopupAlignment, UiPopupPlacement, UiPopupSide,
};


/// Below the anchor, against its start edge, hard against it.
pub(super) const BELOW: UiPopupPlacement = UiPopupPlacement {
    side: UiPopupSide::Bottom,
    alignment: UiPopupAlignment::Start,
    offset: UiLengthPercentage {
        value: 0.0,
        unit: UiLengthPercentageUnit::Px,
    },
};
