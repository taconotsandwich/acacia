//! Everything one canvas's frame does to a scroll offset.
//!
//! A wheel, a pan, a scrollbar and a stepping key are four ways of asking the
//! same question, so a routing pass asks it in one place. What each pointer is
//! over on a bar is read once, before the document is hit tested, because a bar
//! stands in front of the document rather than in it. Every movement is
//! collected as the box that took it and the pixels it took, and the frame's
//! whole answer is published together, in the logical pixels the payload is
//! documented in, so nothing downstream re-derives a scroll.
//!
//! The wheel moves its boxes -- at once, or a step of a glide -- before the
//! document is hit tested for the last time, so a pointer is over what the
//! wheel brought under it in the frame it did so. What moves later in the
//! frame -- a dragged bar, a page key, a pan -- is reported as having moved
//! under the pointer, and the next frame reads what the pointer is over then.
//!
//! How far a box may move is the scroll seam's answer, not this module's; this
//! only says which box is being asked, and in what order.

use acacia_ui_api::{UiActionModifiers, UiPointerButton, UiPointerId};
use acacia_ui_controls::StepOp;
use acacia_window::WindowId;

use crate::action_stream::UiActionStream;
use crate::mounted::MountedUiInstance;

use super::frame::{PointerFrame, PointerFrames};
use super::popup::PopupStack;
use super::publish::push_scroll;
use super::scroll;
use super::scroll::wheel::Over;
use super::{control_kind, ControlKind, UiActionSource};

/// What one canvas's frame does to the boxes on it that scroll.
pub(super) struct Scrolling<'a> {
    /// The window's popups, and the canvas this is: a bar is drawn by its box,
    /// so a modal popup keeps a pointer off the bar exactly as off the box.
    popups: &'a PopupStack,
    canvas: acacia_core::Entity,
    /// What each pointer, in the order the frame reports them, is over on a
    /// scrollbar.
    bars: Vec<Option<scroll::bar::BarHit>>,
    /// Every box this canvas scrolled this frame, and the pixels each took.
    moved: Vec<(u32, [f32; 2])>,
    /// How many of `moved` the pointers were last hit tested after.
    seen: usize,
}

impl<'a> Scrolling<'a> {
    /// Carry every box the wheel set moving to where it has reached at `now`,
    /// then read what every pointer on `canvas` is over on a bar it can reach
    /// past `popups`, from where each pointer is in canvas space.
    pub(super) fn read(
        state: &mut MountedUiInstance,
        positions: &[Option<[f32; 2]>],
        popups: &'a PopupStack,
        canvas: acacia_core::Entity,
        now: f64,
    ) -> Self {
        let moved = scroll::wheel::tick(state, now);
        let mut scrolling = Self {
            popups,
            canvas,
            bars: Vec::new(),
            seen: moved.len(),
            moved,
        };
        scrolling.bars = scrolling.bars(state, positions);
        scrolling
    }

    /// What every pointer, at its position in canvas space, is over on a bar
    /// it can reach.
    fn bars(
        &self,
        state: &MountedUiInstance,
        positions: &[Option<[f32; 2]>],
    ) -> Vec<Option<scroll::bar::BarHit>> {
        positions
            .iter()
            .map(|position| {
                let position = (*position)?;
                scroll::bar::hit(state.scroll_view(), state.root(), position).filter(|hit| {
                    self.popups
                        .reached(state.view(), self.canvas, Some(hit.node))
                        .is_some()
                        && !covered(state, position, hit.node)
                })
            })
            .collect()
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

    /// Hand the primary pointer's wheel reports to what it is over: the bar it
    /// is on, or else the element in `targets`, for which Shift turns the
    /// wheel across the way Slint's Flickable does.
    ///
    /// Says whether a box moved, which leaves what every pointer was found
    /// over stale: the bars are read again here, and the caller hit tests the
    /// document again.
    pub(super) fn wheel(
        &mut self,
        state: &mut MountedUiInstance,
        pointers: &PointerFrames,
        targets: &[Option<u32>],
        positions: &[Option<[f32; 2]>],
        modifiers: UiActionModifiers,
        now: f64,
    ) -> bool {
        let index = pointers.primary_index();
        let Some(position) = positions.get(index).copied().flatten() else {
            return false;
        };
        let over = match self.bars.get(index).copied().flatten() {
            Some(hit) => Over::Bar {
                node: hit.node,
                axis: hit.axis,
            },
            None => match targets.get(index).copied().flatten() {
                Some(node) => Over::Content(node),
                None => return false,
            },
        };
        let before = self.moved.len();
        for &turn in pointers.wheels() {
            let swapped = wheel_axes(turn.travel, modifiers, cfg!(target_os = "macos"));
            self.moved.extend(scroll::wheel::turn(
                state, over, turn, swapped, position, now,
            ));
        }
        if self.moved.len() == before {
            return false;
        }
        self.bars = self.bars(state, positions);
        self.seen = self.moved.len();
        true
    }

    /// Act on what one pointer does to a bar: a press takes hold of it or pages
    /// the track, a pointer that is holding one moves the box as what it took
    /// hold of says, and letting go of a button over itself clicks it. The
    /// hold ends with the button, wherever the pointer has travelled to.
    pub(super) fn bar(
        &mut self,
        state: &mut MountedUiInstance,
        pointer: &PointerFrame,
        index: usize,
        position: Option<[f32; 2]>,
    ) {
        let hit = self.bars.get(index).copied().flatten();
        if !pointer.any_held {
            if let Some(grab) = state.scrollbar_grab.take() {
                if let (true, Some(hit)) = (grab.pointer == pointer.pointer, hit) {
                    self.moved.extend(scroll::bar::release(state, grab, hit));
                }
            }
        }
        let Some(position) = position else {
            return;
        };
        let held = state
            .scrollbar_grab
            .filter(|grab| grab.pointer == pointer.pointer && pointer.any_held);
        let moved = match (pointer.down, hit, held) {
            (Some(button), Some(hit), _) => {
                scroll::bar::press(state, pointer.pointer, button, hit, position)
            }
            (None, _, Some(grab)) => {
                scroll::bar::drag(state, grab, position, pointer.delta != [0.0; 2])
            }
            _ => None,
        };
        self.moved.extend(moved);
    }

    /// Draw hovered the bar the pointer at `index` is holding, or else the one
    /// it is on, and every other bar at rest.
    pub(super) fn hover(&self, state: &mut MountedUiInstance, index: usize) {
        let hovered = state
            .scrollbar_grab
            .map(|grab| (grab.node, grab.hover()))
            .or_else(|| {
                let hit = self.bars.get(index).copied().flatten()?;
                Some((hit.node, hit.hover()))
            });
        scroll::bar::hover(state, hovered);
    }

    /// What each pointer presses, for telling a press on a popup from one away
    /// from it: the box whose bar it is on, or else the element in `targets`.
    /// A bar is drawn by the box it belongs to, so a press on a menu's own bar
    /// is a press on the menu.
    pub(super) fn owners(&self, targets: &[Option<u32>]) -> Vec<Option<u32>> {
        targets
            .iter()
            .enumerate()
            .map(|(index, &target)| {
                self.bars
                    .get(index)
                    .copied()
                    .flatten()
                    .map(|hit| hit.node)
                    .or(target)
            })
            .collect()
    }

    /// Stop every box holding `over` where the wheel had it gliding, when the
    /// primary button presses there, the way a press stops Slint's Flickable.
    pub(super) fn press(state: &mut MountedUiInstance, pointer: &PointerFrame, over: Option<u32>) {
        if let (Some(UiPointerButton::Primary), Some(over)) = (pointer.down, over) {
            scroll::wheel::stop(state, over);
        }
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

    /// Move the box a pan drags by the pixels the contact dragged the content,
    /// with positive carrying it right and down.
    pub(super) fn pan(&mut self, state: &mut MountedUiInstance, panned: Option<(u32, [f32; 2])>) {
        if let Some((node, travel)) = panned {
            self.moved.extend(scroll::travel(state, node, travel));
        }
    }

    /// Publish what each box took, once the frame has asked everything it is
    /// going to ask, and say whether content moved under a pointer after the
    /// frame last read what the pointer is over. A box that lays its rows out
    /// as they come into view counts whenever it moved, because the rows it
    /// moved to have no place until layout runs.
    pub(super) fn publish(
        self,
        state: &MountedUiInstance,
        mut stream: Option<&mut UiActionStream>,
        canvas: acacia_core::Entity,
        window: WindowId,
        modifiers: UiActionModifiers,
    ) -> bool {
        let stale = self.moved.len() > self.seen
            || self
                .moved
                .iter()
                .any(|&(node, _)| state.nodes[node as usize].virtual_extent.is_some());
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
        stale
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

/// Whether an open popup stands over `position` in front of the box `node`
/// whose bar is there. A popup is drawn over the document, so where it covers
/// the bar of a box outside it, the pointer is on the popup, not on the bar.
fn covered(state: &MountedUiInstance, position: [f32; 2], node: u32) -> bool {
    let view = state.view();
    super::hit_test::hit_test_canvas_at(state, position).is_some_and(|top| {
        state.popups.iter().any(|popup| {
            super::focus::contains(view, popup.node, top)
                && !super::focus::contains(view, popup.node, node)
        })
    })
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
