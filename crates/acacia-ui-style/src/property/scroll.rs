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

/// One of the engine's `scrollbar-*` lengths: `auto`, which is the engine's
/// own bar, or a pixel length.
///
/// A bar is no box, so it has nothing a percentage could resolve against, and
/// a length is a pixel length or nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum ScrollbarLength {
    /// The engine's own bar.
    #[default]
    Auto,
    /// A pixel length.
    Px(f32),
}

impl ScrollbarLength {
    /// This length, with `auto` standing for `fallback`.
    pub fn or(self, fallback: f32) -> f32 {
        match self {
            Self::Auto => fallback,
            Self::Px(value) => value,
        }
    }
}

/// One of the engine's `scrollbar-*` colours: `auto`, which is the engine's
/// own bar, or a colour.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum ScrollbarColor {
    /// The engine's own bar.
    #[default]
    Auto,
    /// An authored colour.
    Color(super::Color),
}

impl ScrollbarColor {
    /// The authored colour, or `None` where this is `auto`.
    pub fn authored(self) -> Option<super::Color> {
        match self {
            Self::Auto => None,
            Self::Color(color) => Some(color),
        }
    }
}

/// How the bars of a box that scrolls are drawn.
///
/// A bar is a strip `size` deep along the box's far edge. Its thumb sits
/// `thumb_inset` in from that edge, `thumb_size` deep, and travels the strip
/// kept `track_inset` clear of either end. While a pointer is on the bar or
/// dragging its thumb, the bar is drawn hovered: its thumb `hover_thumb_size`
/// deep on a strip of `hover_track_color`.
///
/// Every value starts as `auto`, which is the engine's own bar, so a document
/// that writes none of them draws the bar it always did. They inherit, as
/// `scrollbar-visibility` does, so one rule at the top of a screen styles every
/// list under it. A bar is drawn over the box's own edge, so none of them lays
/// anything out again.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ScrollbarStyle {
    /// `scrollbar-size`: how deep the strip is.
    pub size: ScrollbarLength,
    /// `scrollbar-thumb-size`: how deep the thumb is at rest. `auto` fills
    /// the strip inside `thumb_inset`.
    pub thumb_size: ScrollbarLength,
    /// `scrollbar-hover-thumb-size`: how deep the thumb is while the bar is
    /// hovered. `auto` keeps the size it has at rest.
    pub hover_thumb_size: ScrollbarLength,
    /// `scrollbar-thumb-min-length`: the shortest the thumb is drawn.
    pub thumb_min_length: ScrollbarLength,
    /// `scrollbar-track-inset`: how far short of either end of the strip the
    /// thumb stops.
    pub track_inset: ScrollbarLength,
    /// `scrollbar-thumb-inset`: how far in from the box's edge the thumb
    /// sits.
    pub thumb_inset: ScrollbarLength,
    /// `scrollbar-radius`: how round the strip and the thumb are, each held
    /// to half its own depth.
    pub radius: ScrollbarLength,
    /// `scrollbar-thumb-color`.
    pub thumb_color: ScrollbarColor,
    /// `scrollbar-track-color`: the strip's colour at rest.
    pub track_color: ScrollbarColor,
    /// `scrollbar-hover-track-color`: the strip's colour while the bar is
    /// hovered. `auto` keeps the colour it has at rest.
    pub hover_track_color: ScrollbarColor,
}
