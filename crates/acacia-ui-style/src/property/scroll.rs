//! The value types of the scrolling longhands.
//!
//! They are grouped here because they are one concern: what an author lets a
//! scroll do at the edge of a box, which is read where a wheel or a pan is
//! routed rather than where anything is laid out or painted.

use acacia_core::Color;
use acacia_curve::Ease;
use serde::{Deserialize, Serialize};

use super::AutoColor;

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

/// `scrollbar-button-shape`: what a bar draws at either end of its strip.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScrollbarButtonShape {
    /// No buttons: the whole strip is track, as on the engine's own bar.
    #[default]
    None,
    /// A rounded triangle pointing toward its own end of the strip.
    Triangle,
}

/// `scrollbar-track-press`: what a press on the bar beside the thumb does.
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

/// How one part of a bar moves to a new value: over `duration` seconds, once
/// `delay` seconds have passed, paced by `timing`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScrollbarMotion {
    pub duration: f32,
    pub delay: f32,
    pub timing: Ease,
}

/// `scrollbar-transition`: which parts of a bar ease to a new value, and how.
///
/// A bar is no element, so the `transition-*` longhands have nothing to name
/// its parts by; this names them. A part no entry names jumps, which is the
/// initial value for all of them. A new value starts from wherever the part
/// is drawn at that moment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ScrollbarTransition {
    /// `thumb-size`: the thumb's depth across the bar.
    pub thumb_size: Option<ScrollbarMotion>,
    /// `thumb-length`: the thumb's length along the bar, which is also what
    /// places it.
    pub thumb_length: Option<ScrollbarMotion>,
    /// `button-color`: the colour a button's shape is filled with.
    pub button_color: Option<ScrollbarMotion>,
    /// `button-width` and `button-height`: the size a button's shape is drawn
    /// at, across the screen and down it.
    pub button_width: Option<ScrollbarMotion>,
    pub button_height: Option<ScrollbarMotion>,
}

/// How the bars of a box that scrolls are drawn.
///
/// A bar is a strip `size` deep along the box's far edge. Its thumb sits
/// `thumb_inset` in from that edge, `thumb_size` deep, and travels the strip
/// kept `track_inset` clear of either end. While a pointer is on the bar or
/// dragging its thumb, the bar is drawn hovered: its thumb `hover_thumb_size`
/// deep on a strip of `hover_track_color`.
///
/// A bar may draw a button at either end, shown only while it is hovered, that
/// moves the box `button_step` toward its end when clicked.
///
/// Every value starts as `auto`, `none` or `page`, which is the engine's own
/// bar, so a document that writes none of them draws the bar it always did.
/// They inherit, as `scrollbar-visibility` does, so one rule at the top of a
/// screen styles every list under it. A bar is drawn over the box's own edge,
/// so none of them lays anything out again.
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
    pub thumb_color: AutoColor,
    /// `scrollbar-track-color`: the strip's colour at rest.
    pub track_color: AutoColor,
    /// `scrollbar-hover-track-color`: the strip's colour while the bar is
    /// hovered. `auto` keeps the colour it has at rest.
    pub hover_track_color: AutoColor,
    /// `scrollbar-button-shape`: the shape each end's button draws.
    pub button_shape: ScrollbarButtonShape,
    /// `scrollbar-button-breadth`: how wide a button is across the bar.
    /// `auto` is half the strip.
    pub button_breadth: ScrollbarLength,
    /// `scrollbar-button-length`: how long a button is along the bar. `auto`
    /// is three quarters of its breadth.
    pub button_length: ScrollbarLength,
    /// `scrollbar-button-inset`: how far in from its end of the strip a button
    /// sits. `auto` is as far as it sits from either side.
    pub button_inset: ScrollbarLength,
    /// `scrollbar-button-radius`: how round the corners of a button's shape
    /// that face the thumb are. `auto` is sharp.
    pub button_radius: ScrollbarLength,
    /// `scrollbar-button-tip-radius`: how round the tip of a button's shape
    /// is. `auto` is the corners' radius.
    pub button_tip_radius: ScrollbarLength,
    /// `scrollbar-button-color`: a button's colour at rest. `auto` is the
    /// thumb's.
    pub button_color: AutoColor,
    /// `scrollbar-hover-button-color`: a button's colour while the pointer is
    /// on it. `auto` keeps its colour at rest.
    pub hover_button_color: AutoColor,
    /// `scrollbar-active-button-color`: a button's colour while it is held
    /// down. `auto` keeps its hovered colour.
    pub active_button_color: AutoColor,
    /// `scrollbar-active-button-shrink`: how much narrower a button's shape is
    /// drawn while it is held down, its height keeping its proportions.
    /// `auto` is none.
    pub active_button_shrink: ScrollbarLength,
    /// `scrollbar-button-step`: how far a click on a button moves the box.
    /// `auto` is one line.
    pub button_step: ScrollbarLength,
    /// `scrollbar-track-press`: what a press on the bar beside the thumb does.
    pub track_press: ScrollbarTrackPress,
    /// `scrollbar-transition`: which parts of the bar ease to a new value.
    pub transition: ScrollbarTransition,
}
