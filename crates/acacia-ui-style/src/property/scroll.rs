//! The value types of the scrolling longhands.
//!
//! They are grouped here because they are one concern: what an author lets a
//! scroll do at the edge of a box, which is read where a wheel or a pan is
//! routed rather than where anything is laid out or painted.

use serde::{Deserialize, Serialize};

/// CSS `overscroll-behavior-x` and `overscroll-behavior-y`: what a scroll does
/// once this box has no more room along the axis.
///
/// The value is read only on a scroll container, because only a scroll
/// container is ever asked. `Auto` is the initial value: a scroll that runs
/// out of room here carries on to whatever holds the box, which is what makes
/// a wheel over an exhausted list move the page under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Overscroll {
    /// The scroll carries on to the boxes that hold this one.
    Auto,
    /// The scroll stops here: the box takes what room it has and the rest
    /// reaches nothing.
    Contain,
    /// As `Contain`, and the box refuses its own overscroll affordance as
    /// well. The engine draws no such affordance -- nothing bounces, glows or
    /// pulls to refresh -- so the two differ in what they promise and not yet
    /// in what happens.
    None,
}

impl Overscroll {
    /// Whether a scroll that has exhausted this box carries on past it.
    pub fn chains(self) -> bool {
        matches!(self, Overscroll::Auto)
    }
}

/// When a scroll container shows a scrollbar for an axis it scrolls.
///
/// The engine's scrollbars are drawn over the box's own edge rather than given
/// room of their own, so this decides what is drawn and never what is laid
/// out: a value changing repaints and lays nothing out again.
///
/// Inherited, like the `scrollbar-*` properties CSS already has: an author who
/// wants one answer for a whole screen writes it once at the top rather than
/// on every list beneath it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScrollbarVisibility {
    /// Shown while the axis has somewhere to scroll to, and not otherwise.
    Auto,
    /// Shown wherever the axis is a scroll container, even with nowhere to go.
    Always,
    /// Never shown. The axis still scrolls -- a wheel, a pan and a scroll into
    /// view all reach it -- with nothing drawn to say so.
    Hidden,
}
