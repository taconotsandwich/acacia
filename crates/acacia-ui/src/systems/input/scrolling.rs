//! Everything one canvas's frame does to a scroll offset.
//!
//! A wheel, a pan, a scrollbar and a stepping key are four ways of asking the
//! same question, so a routing pass asks it in one place. What each pointer is
//! over on a bar is read once, before the document is hit tested, because a bar
//! stands in front of the document rather than in it. Every movement is
//! collected as the box that took it and the pixels it took, and the frame's
//! whole answer is published together, in the logical pixels the payload is
//! documented in, so nothing downstream re-derives a scroll. Whether anything
//! moved is part of the answer, because content that moved under a still
//! pointer changes what that pointer is over.
//!
//! How far a box may move is the scroll seam's answer, not this module's; this
//! only says which box is being asked, and in what order.

use acacia_ui_api::{UiActionModifiers, UiPointerId};
use acacia_ui_controls::StepOp;
use acacia_window::WindowId;

use crate::action_stream::UiActionStream;
use crate::mounted::MountedUiInstance;

use super::frame::PointerFrame;
use super::publish::push_scroll;
use super::scroll;
use super::{control_kind, ControlKind, UiActionSource};

/// What one canvas's frame does to the boxes on it that scroll.
pub(super) struct Scrolling {
    /// What each pointer, in the order the frame reports them, is over on a
    /// scrollbar.
    bars: Vec<Option<scroll::bar::BarHit>>,
    /// Every box this canvas scrolled this frame, and the pixels each took.
    moved: Vec<(u32, [f32; 2])>,
}

impl Scrolling {
    /// Read what every pointer on the canvas is over on a bar, from where each
    /// pointer is in canvas space.
    pub(super) fn read(state: &MountedUiInstance, positions: &[Option<[f32; 2]>]) -> Self {
        Self {
            bars: positions
                .iter()
                .map(|position| {
                    position.and_then(|position| {
                        scroll::bar::hit(state.scroll_view(), state.root(), position)
                    })
                })
                .collect(),
            moved: Vec::new(),
        }
    }

    /// Whether the pointer at `index` belongs to a bar rather than to the
    /// document: it is on one, or it is still holding one after travelling off
    /// it. Such a pointer is over nothing, so it presses nothing, focuses
    /// nothing, clicks nothing and drags nothing.
    pub(super) fn takes(
        &self,
        state: &MountedUiInstance,
        index: usize,
        pointer: UiPointerId,
    ) -> bool {
        self.bars[index].is_some()
            || state
                .scrollbar_grab
                .is_some_and(|grab| grab.pointer == pointer)
    }

    /// Act on what one pointer does to a bar: a press takes hold of a thumb or
    /// pages the track, and a pointer that is holding one puts the box where
    /// the thumb it is dragging now points. The hold ends with the button,
    /// wherever the pointer has travelled to.
    pub(super) fn bar(
        &mut self,
        state: &mut MountedUiInstance,
        pointer: &PointerFrame,
        index: usize,
        position: Option<[f32; 2]>,
    ) {
        if !pointer.any_held {
            state.scrollbar_grab = None;
        }
        let Some(position) = position else {
            return;
        };
        let held = state
            .scrollbar_grab
            .filter(|grab| grab.pointer == pointer.pointer && pointer.any_held);
        let moved = match (pointer.down, self.bars[index], held) {
            (Some(_), Some(hit), _) => scroll::bar::press(state, pointer.pointer, hit, position),
            (None, _, Some(grab)) => scroll::bar::drag(state, grab, position),
            _ => None,
        };
        self.moved.extend(moved);
    }

    /// Move the box the focused element sits in the way a stepping key asks,
    /// so a page or a jump to either end moves what is on screen.
    ///
    /// The keys a box takes are the ones the focused control did not: a slider
    /// steps itself first. Nothing happens where focus sits in no box that
    /// scrolls.
    pub(super) fn keys(&mut self, state: &mut MountedUiInstance, op: Option<StepOp>) {
        let (Some(op), Some(focused)) = (op, state.focused_node) else {
            return;
        };
        let stepped_control = matches!(
            control_kind(state.view(), focused),
            Some(
                ControlKind::SplitView
                    | ControlKind::Tab
                    | ControlKind::Slider
                    | ControlKind::Radio
                    | ControlKind::TextInput
                    | ControlKind::Select
                    | ControlKind::Option
            )
        ) && !state.is_disabled(focused);
        if !stepped_control {
            self.moved.extend(scroll::step(state, focused, op));
        }
    }

    /// Move the box a wheel turns over, and the box a pan drags.
    ///
    /// The two are one movement, which is why they arrive here together: both
    /// are how far the content travels, in logical pixels, with positive
    /// carrying it right and down. The wheel of the primary `pointer`, at
    /// `index`, reaches the box it is over, or the box a bar it is over stands
    /// for, and Shift turns it across the way Slint's Flickable does.
    pub(super) fn travel(
        &mut self,
        state: &mut MountedUiInstance,
        hovered: Option<u32>,
        index: usize,
        pointer: &PointerFrame,
        modifiers: UiActionModifiers,
        panned: Option<(u32, [f32; 2])>,
    ) {
        let over = hovered.or_else(|| self.bars.get(index).copied().flatten().map(|hit| hit.node));
        if let Some(over) = over.filter(|_| pointer.scroll != [0.0, 0.0]) {
            let wheel = wheel_axes(pointer.scroll, modifiers, cfg!(target_os = "macos"));
            self.moved.extend(scroll::travel(state, over, wheel));
        }
        if let Some((node, travel)) = panned {
            self.moved.extend(scroll::travel(state, node, travel));
        }
    }

    /// Publish what each box took, once the frame has asked everything it is
    /// going to ask, and say whether any box moved.
    pub(super) fn publish(
        self,
        state: &MountedUiInstance,
        mut stream: Option<&mut UiActionStream>,
        canvas: acacia_core::Entity,
        window: WindowId,
        modifiers: UiActionModifiers,
    ) -> bool {
        let moved = !self.moved.is_empty();
        for (node, delta) in self.moved {
            push_scroll(
                stream.as_deref_mut(),
                canvas,
                UiActionSource::new(state, node),
                window,
                modifiers,
                delta,
            );
        }
        moved
    }
}

/// The wheel as a box reads it. Shift turns a vertical wheel horizontal and a
/// horizontal one vertical, swapping the axes as Slint's Flickable does,
/// except on macOS, where the platform reports a shifted wheel already turned.
fn wheel_axes(wheel: [f32; 2], modifiers: UiActionModifiers, macos: bool) -> [f32; 2] {
    if modifiers.contains(UiActionModifiers::SHIFT) && !macos {
        [wheel[1], wheel[0]]
    } else {
        wheel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_swaps_the_wheel_axes_everywhere_but_macos() {
        let shift = UiActionModifiers::SHIFT;
        assert_eq!(wheel_axes([1.0, -2.0], shift, false), [-2.0, 1.0]);
        assert_eq!(wheel_axes([1.0, -2.0], shift, true), [1.0, -2.0]);
        assert_eq!(
            wheel_axes([1.0, -2.0], UiActionModifiers::EMPTY, false),
            [1.0, -2.0]
        );
    }
}
