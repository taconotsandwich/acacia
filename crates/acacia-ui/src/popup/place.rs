//! Where one popup lands.
//!
//! Placement is arithmetic over four rectangles and nothing else: the anchor
//! box, the popup's own box, the viewport, and the answer. It is stated here as
//! a free function over those numbers so that the frame pass has no geometry of
//! its own and a test can ask the question without a canvas.
//!
//! The order is the one the plan fixes and every popup follows: the preferred
//! side first, then a flip to the opposite side when the preferred one does not
//! fit and the opposite one does, then a shift along both axes to bring what is
//! left of the box inside the viewport. Flipping is a choice between two whole
//! sides and shifting is a slide that keeps the side it was given, so doing
//! them in this order is what makes a popup that fits somewhere land there
//! rather than half-off an edge it could have avoided. A popup that is placed
//! on its side skips the flip and is only shifted.
//!
//! The answer lands on whole pixels, as layout puts every other box, so a
//! popup centred against an anchor of odd width draws its edges crisp.

use acacia_ui_api::{
    UiLengthPercentage, UiLengthPercentageUnit, UiPopupAlignment, UiPopupPlacement, UiPopupSide,
};

/// One popup's settled position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedPopup {
    /// The popup box's top-left corner, in the canvas coordinates every other
    /// box is measured in.
    pub origin: [f32; 2],
    /// The side the popup actually opened on, which is the preferred side
    /// unless collision handling flipped it. A caller that draws a tail or
    /// reports the placement reads this rather than what was asked for.
    pub side: UiPopupSide,
    /// How far the box landed from where its side and alignment put it: the
    /// shift into view and the rounding onto whole pixels. A part of the popup
    /// that points at the anchor moves back by this much to keep pointing at
    /// it.
    pub slide: [f32; 2],
}

/// Whether a side runs along x. `Left` and `Right` open across the box, so
/// their main axis is the horizontal one and their alignment runs vertically.
fn main_axis(side: UiPopupSide) -> usize {
    match side {
        UiPopupSide::Left | UiPopupSide::Right => 0,
        UiPopupSide::Top | UiPopupSide::Bottom => 1,
    }
}

/// The side across the anchor from `side`.
fn opposite(side: UiPopupSide) -> UiPopupSide {
    match side {
        UiPopupSide::Top => UiPopupSide::Bottom,
        UiPopupSide::Bottom => UiPopupSide::Top,
        UiPopupSide::Left => UiPopupSide::Right,
        UiPopupSide::Right => UiPopupSide::Left,
    }
}

/// Whether `side` opens towards the low end of its axis.
fn leading(side: UiPopupSide) -> bool {
    matches!(side, UiPopupSide::Top | UiPopupSide::Left)
}

/// The gap between the anchor and the popup, in pixels.
///
/// A percentage is a percentage of the anchor's own extent along the side the
/// popup opens on, so an offset stated once carries the same meaning against
/// anchors of different sizes. Only pixels and percentages resolve: the other
/// units need a font or a viewport, neither of which a placement is measured
/// against, so a length in one of them is no gap at all.
fn offset_px(offset: UiLengthPercentage, anchor_extent: f32) -> f32 {
    let value = match offset.unit {
        UiLengthPercentageUnit::Px => offset.value,
        UiLengthPercentageUnit::Percent => offset.value / 100.0 * anchor_extent,
        _ => 0.0,
    };
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

/// The popup's leading edge along the axis `side` opens on.
fn main_position(side: UiPopupSide, anchor: [f32; 4], size: [f32; 2], gap: f32) -> f32 {
    let axis = main_axis(side);
    let (start, extent) = (anchor[axis], anchor[axis + 2]);
    if leading(side) {
        start - size[axis] - gap
    } else {
        start + extent + gap
    }
}

/// The popup's leading edge along the axis it lines up on.
fn cross_position(
    side: UiPopupSide,
    alignment: UiPopupAlignment,
    anchor: [f32; 4],
    size: [f32; 2],
) -> f32 {
    let axis = 1 - main_axis(side);
    let (start, extent) = (anchor[axis], anchor[axis + 2]);
    match alignment {
        UiPopupAlignment::Start => start,
        UiPopupAlignment::Center => start + (extent - size[axis]) / 2.0,
        UiPopupAlignment::End => start + extent - size[axis],
    }
}

/// Whether the popup opened on `side` lies inside the viewport along the axis
/// that side opens on.
fn fits(side: UiPopupSide, anchor: [f32; 4], size: [f32; 2], viewport: [f32; 4], gap: f32) -> bool {
    let axis = main_axis(side);
    let start = main_position(side, anchor, size, gap);
    start >= viewport[axis] && start + size[axis] <= viewport[axis] + viewport[axis + 2]
}

/// `value` moved the shortest distance that puts a run of `extent` inside
/// `low..=high`.
///
/// A box longer than the space it is being fitted into cannot be inside it, so
/// it is pinned to the low edge and overruns the far one: showing its start is
/// what a reader can use, and showing its end is not.
fn shift(value: f32, extent: f32, low: f32, high: f32) -> f32 {
    value.min(high - extent).max(low)
}

/// Where `size` lands against `anchor` inside `viewport`.
///
/// `anchor` is `[x, y, width, height]` in canvas coordinates; a popup anchored
/// to a point rather than a box passes a zero-sized one, which every rule below
/// reads without a case of its own. `viewport` is the box the popup is kept
/// inside, in the same coordinates: the canvas itself, or for a canvas
/// mounted in another, the canvas the window draws them in, so a popup is the
/// window's rather than its element's.
pub fn place_popup(
    anchor: [f32; 4],
    size: [f32; 2],
    viewport: [f32; 4],
    placement: UiPopupPlacement,
) -> PlacedPopup {
    place(anchor, size, viewport, placement, true)
}

/// Where `size` lands against `anchor` on the side it asked for, whether that
/// side has room or not: a popup that does not fit is shifted into view and
/// never flipped, so it stays on the side its author drew it for.
pub fn place_popup_on_side(
    anchor: [f32; 4],
    size: [f32; 2],
    viewport: [f32; 4],
    placement: UiPopupPlacement,
) -> PlacedPopup {
    place(anchor, size, viewport, placement, false)
}

fn place(
    anchor: [f32; 4],
    size: [f32; 2],
    viewport: [f32; 4],
    placement: UiPopupPlacement,
    flip: bool,
) -> PlacedPopup {
    let preferred = placement.side;
    let gap = offset_px(placement.offset, anchor[main_axis(preferred) + 2]);
    // The flip is a choice between two sides and not a search: the opposite
    // side is taken only when it is the one that fits, so a popup that fits
    // nowhere stays where the author asked for it and is shifted into view.
    let side = if !flip || fits(preferred, anchor, size, viewport, gap) {
        preferred
    } else {
        let other = opposite(preferred);
        if fits(other, anchor, size, viewport, gap) {
            other
        } else {
            preferred
        }
    };

    let axis = main_axis(side);
    let mut wanted = [0.0f32; 2];
    wanted[axis] = main_position(side, anchor, size, gap);
    wanted[1 - axis] = cross_position(side, placement.alignment, anchor, size);
    let shifted = [
        shift(wanted[0], size[0], viewport[0], viewport[0] + viewport[2]),
        shift(wanted[1], size[1], viewport[1], viewport[1] + viewport[3]),
    ];
    let origin = shifted.map(f32::round);
    PlacedPopup {
        origin,
        side,
        slide: [origin[0] - wanted[0], origin[1] - wanted[1]],
    }
}
