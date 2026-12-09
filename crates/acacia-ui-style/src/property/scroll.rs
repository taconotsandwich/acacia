//! The value types of the scrolling longhands.
//!
//! They are grouped here because they are one concern: what an author lets a
//! scroll do at the edge of a box, which is read where a wheel or a pan is
//! routed rather than where anything is laid out or painted.

use acacia_core::Color;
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

/// `-acacia-scrollbar-track-press`: what a press on the bar beside the thumb does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScrollbarTrackPress {
    /// The box pages once toward the press, as a desktop bar does.
    #[default]
    Page,
    /// The press moves nothing. Dragging from it, or from the thumb, moves
    /// the box by the pointer's travel at the thumb's own rate, so the box
    /// never jumps to where the press landed.
    Drag,
}

/// CSS `scrollbar-width`: preferred thickness of scrollbars on a box.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScrollbarWidth {
    #[default]
    Auto,
    Thin,
    None,
}

/// CSS `scrollbar-color`: `auto | <color> <color>` (thumb then track).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum ScrollbarColors {
    #[default]
    Auto,
    Custom {
        thumb: Color,
        track: Color,
    },
}

/// CSS `scrollbar-gutter`: whether space is reserved for scrollbars.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScrollbarGutter {
    #[default]
    Auto,
    Stable,
    StableBothEdges,
}

/// CSS `scroll-behavior`: `auto | smooth`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScrollBehavior {
    #[default]
    Auto,
    Smooth,
}

/// Axis captured by CSS `scroll-snap-type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScrollSnapAxis {
    X,
    Y,
    Block,
    Inline,
    Both,
}

/// Strictness modifier of CSS `scroll-snap-type`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScrollSnapStrictness {
    #[default]
    Proximity,
    Mandatory,
}

/// CSS `scroll-snap-type`: `none | [ x | y | block | inline | both ] [ mandatory | proximity ]?`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScrollSnapType {
    #[default]
    None,
    Typed {
        axis: ScrollSnapAxis,
        strictness: ScrollSnapStrictness,
    },
}

/// One axis value of CSS `scroll-snap-align`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScrollSnapAlignValue {
    #[default]
    None,
    Start,
    End,
    Center,
}

/// CSS `scroll-snap-align`: `[ none | start | end | center ]{1,2}`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScrollSnapAlign {
    pub block: ScrollSnapAlignValue,
    pub inline: ScrollSnapAlignValue,
}

/// CSS `overflow-anchor`: `auto | none`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverflowAnchor {
    #[default]
    Auto,
    None,
}
