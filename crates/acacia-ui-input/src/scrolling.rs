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

use std::collections::HashMap;

use acacia_ui_api::{UiActionModifiers, UiPointerButton, UiPointerId};
use acacia_ui_controls::StepOp;
use acacia_window::WindowId;

use acacia_ui_mount::action_events::UiActionSink;
use acacia_ui_mount::mounted::{MountedUiInstance, UiDocumentStore};

use super::popup::PopupStack;
use super::scroll;
use super::scroll::wheel::Reach;
use super::{ControlKind, control_kind};
use super::{UiInputPointerFrame, UiInputPointerStep, UiPanned};
use acacia_ui_mount::systems::push_scroll;

/// What the wheel moved on hosts the routing pass has not reached yet, by
/// canvas. A host comes after the canvases mounted in it, and publishes what
/// its boxes took on its own turn.
pub(super) type Carried = HashMap<acacia_core::Entity, Vec<(u32, [f32; 2])>>;

pub(super) type Panned = UiPanned;

/// Where the primary pointer's wheel reports go: what they landed on, and
/// then the element each host holds the canvas at, outwards. `bar` is the
/// axis of the bar they landed on, if they landed on one.
pub(super) struct Aim {
    reach: Vec<Reach>,
    bar: Option<usize>,
}

impl Aim {
    /// The element on this canvas the wheel landed on: the box under the
    /// pointer, or the box whose bar it is over.
    pub(super) fn target(&self) -> u32 {
        self.reach[0].node
    }
}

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
    /// Whether the wheel moved a box on a host, which moves this canvas
    /// under its pointers after they were read.
    moved_host: bool,
}

impl<'a> Scrolling<'a> {
    /// Carry every box the wheel set moving to where it has reached at `now`,
    /// take what the wheel already moved here from `carried`, then read what
    /// every pointer on `canvas` is over on a bar it can reach past `popups`,
    /// from where each pointer is in canvas space.
    pub(super) fn read(
        state: &mut MountedUiInstance,
        positions: &[Option<[f32; 2]>],
        popups: &'a PopupStack,
        canvas: acacia_core::Entity,
        carried: &mut Carried,
        now: f64,
    ) -> Self {
        let mut moved = scroll::wheel::tick(state, now);
        moved.extend(carried.remove(&canvas).into_iter().flatten());
        let mut scrolling = Self {
            popups,
            canvas,
            bars: Vec::new(),
            seen: moved.len(),
            moved,
            moved_host: false,
        };
        scrolling.bars = scrolling.bars(state, positions);
        scrolling
    }

    /// What every pointer, at its position in canvas space, is over on a bar
    /// it can reach.
    fn bars(&self, state: &MountedUiInstance, positions: &[Option<[f32; 2]>]) -> Vec<Option<scroll::bar::BarHit>> {
        positions
            .iter()
            .map(|position| {
                let position = (*position)?;
                bar_at(state, position)
                    .filter(|hit| self.popups.reached(state.view(), self.canvas, Some(hit.node)).is_some())
            })
            .collect()
    }

    /// Whether the pointer at `index` belongs to a bar rather than to the
    /// document: it is on one, or it is still holding one after travelling off
    /// it. Such a pointer is over nothing, so it presses nothing, focuses
    /// nothing, clicks nothing and drags nothing.
    pub(super) fn takes(&self, state: &MountedUiInstance, index: usize, pointer: UiPointerId) -> bool {
        self.bars[index].is_some() || state.scrollbar_grab.is_some_and(|grab| grab.pointer == pointer)
    }

    /// Where the primary pointer's wheel reports go: the bar it is on, or
    /// else the element in `targets`, and after either the element each of
    /// `hosts` holds this canvas at, outwards.
    pub(super) fn aim(
        &self,
        pointers: &UiInputPointerStep,
        targets: &[Option<u32>],
        positions: &[Option<[f32; 2]>],
        hosts: &[Reach],
    ) -> Option<Aim> {
        let index = pointers.primary;
        let position = positions.get(index).copied().flatten()?;
        let (node, bar) = match self.bars.get(index).copied().flatten() {
            Some(hit) => (hit.node, Some(hit.axis)),
            None => (targets.get(index).copied().flatten()?, None),
        };
        let landed = Reach {
            canvas: self.canvas,
            node,
            position,
        };
        let mut reach = vec![landed];
        reach.extend_from_slice(hosts);
        Some(Aim { reach, bar })
    }

    /// Hand the primary pointer's wheel reports along `aim`, for which Shift
    /// turns the wheel across the way Slint's Flickable does. A host is
    /// carried to where its own glides have reached before a report is
    /// offered to its boxes, and what moves there waits in `carried` for the
    /// host's own turn of the routing pass.
    ///
    /// Says whether a box on this canvas moved, which leaves what every
    /// pointer was found over stale: [`Self::reread`] reads the bars again,
    /// and the caller hit tests the document again.
    pub(super) fn wheel(
        &mut self,
        store: &mut UiDocumentStore,
        aim: Option<Aim>,
        carried: &mut Carried,
        pointers: &UiInputPointerStep,
        modifiers: UiActionModifiers,
        now: f64,
    ) -> bool {
        let (Some(aim), false) = (aim, pointers.wheels.is_empty()) else {
            return false;
        };
        for host in &aim.reach[1..] {
            if let Some(state) = store.get_mut(host.canvas) {
                let ticked = scroll::wheel::tick(state, now);
                carried.entry(host.canvas).or_default().extend(ticked);
            }
        }
        let before = self.moved.len();
        for wheel in &pointers.wheels {
            let turn = scroll::wheel::WheelTurn {
                phase: match wheel.phase {
                    super::UiInputWheelPhase::Started => acacia_window::WindowWheelPhase::Started,
                    super::UiInputWheelPhase::Moved => acacia_window::WindowWheelPhase::Moved,
                    super::UiInputWheelPhase::Ended => acacia_window::WindowWheelPhase::Ended,
                    super::UiInputWheelPhase::Cancelled => acacia_window::WindowWheelPhase::Cancelled,
                },
                travel: wheel.travel,
            };
            let swapped = wheel_axes(turn.travel, modifiers, cfg!(target_os = "macos"));
            let turned = scroll::wheel::turn(store, &aim.reach, aim.bar, turn, swapped, now);
            for (canvas, node, took) in turned {
                if canvas == self.canvas {
                    self.moved.push((node, took));
                } else {
                    carried.entry(canvas).or_default().push((node, took));
                    self.moved_host = true;
                }
            }
        }
        self.moved.len() > before
    }

    /// Read the bars again once the wheel has moved a box on this canvas.
    pub(super) fn reread(&mut self, state: &MountedUiInstance, positions: &[Option<[f32; 2]>]) {
        self.bars = self.bars(state, positions);
        self.seen = self.moved.len();
    }

    /// Act on what one pointer does to a bar: a press takes hold of it or pages
    /// the track, a pointer that is holding one moves the box as what it took
    /// hold of says, and letting go of a button over itself clicks it. The
    /// hold ends with the button, wherever the pointer has travelled to.
    pub(super) fn bar(
        &mut self,
        state: &mut MountedUiInstance,
        pointer: &UiInputPointerFrame,
        index: usize,
        position: Option<[f32; 2]>,
    ) {
        let hit = self.bars.get(index).copied().flatten();
        if !pointer.any_held
            && let Some(grab) = state.scrollbar_grab.take()
            && let (true, Some(hit)) = (grab.pointer == pointer.pointer, hit)
        {
            self.moved.extend(scroll::bar::release(state, grab, hit));
        }
        let Some(position) = position else {
            return;
        };
        let held = state
            .scrollbar_grab
            .filter(|grab| grab.pointer == pointer.pointer && pointer.any_held);
        let moved = match (pointer.down, hit, held) {
            (Some(button), Some(hit), _) => scroll::bar::press(state, pointer.pointer, button, hit, position),
            (None, _, Some(grab)) => scroll::bar::drag(state, grab, position, pointer.delta != [0.0; 2]),
            _ => None,
        };
        self.moved.extend(moved);
    }

    /// Draw hovered the bar the pointer at `index` is holding, or else the one
    /// it is on, and every other bar at rest.
    pub(super) fn hover(&self, state: &mut MountedUiInstance, index: usize) {
        let hovered = state.scrollbar_grab.map(|grab| (grab.node, grab.hover())).or_else(|| {
            let hit = self.bars.get(index).copied().flatten()?;
            Some((hit.node, hit.hover()))
        });
        scroll::bar::hover(state, hovered);
    }

    /// The box whose scrollbar `pointer` is holding or hovering, so its owner
    /// keeps `:hover` while the pointer is on its bar.
    pub(super) fn owner_hover(&self, state: &MountedUiInstance, index: usize, pointer: UiPointerId) -> Option<u32> {
        state
            .scrollbar_grab
            .filter(|grab| grab.pointer == pointer)
            .map(|grab| grab.node)
            .or_else(|| self.bars.get(index).copied().flatten().map(|hit| hit.node))
    }

    /// What each pointer presses, for telling a press on a popup from one away
    /// from it: the box whose bar it is on, or else the element in `targets`.
    /// A bar is drawn by the box it belongs to, so a press on a menu's own bar
    /// is a press on the menu.
    pub(super) fn owners(&self, targets: &[Option<u32>]) -> Vec<Option<u32>> {
        targets
            .iter()
            .enumerate()
            .map(|(index, &target)| self.bars.get(index).copied().flatten().map(|hit| hit.node).or(target))
            .collect()
    }

    /// Stop every box holding `over` where the wheel had it gliding, when the
    /// primary button presses there, the way a press stops Slint's Flickable.
    pub(super) fn press(state: &mut MountedUiInstance, pointer: &UiInputPointerFrame, over: Option<u32>) {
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

    /// Move the box a pan drags by the pixels the contact dragged the content.
    /// Each box it moves holds the pan until it ends, and lifting the finger
    /// at `now` flings the boxes it was still moving.
    pub(super) fn pan(&mut self, state: &mut MountedUiInstance, panned: Panned, now: f64) {
        match panned {
            Panned::Moved(node, travel) => {
                let moved = scroll::travel(state, node, travel);
                scroll::wheel::touch::follow(state, &moved, now);
                self.moved.extend(moved);
            }
            Panned::Resting => {}
            Panned::Lifted => scroll::wheel::touch::release(state, true, now),
            Panned::Nothing => scroll::wheel::touch::release(state, false, now),
        }
    }

    /// Publish what each box took, once the frame has asked everything it is
    /// going to ask, and say whether content moved under a pointer after the
    /// frame last read what the pointer is over. A box that lays its rows out
    /// as they come into view counts whenever it moved, because the rows it
    /// moved to have no place until layout runs.
    pub(super) fn publish(
        self,
        state: &mut MountedUiInstance,
        mut stream: Option<&mut UiActionSink<'_>>,
        canvas: acacia_core::Entity,
        window: WindowId,
        modifiers: UiActionModifiers,
    ) -> bool {
        let stale = self.moved_host
            || self.moved.len() > self.seen
            || self.moved.iter().any(|&(node, _)| {
                state
                    .view()
                    .live_node(node)
                    .is_some_and(|live| live.state().virtual_extent.is_some())
            });
        for (node, delta) in self.moved {
            push_scroll(stream.as_deref_mut(), canvas, state, node, window, modifiers, delta);
        }
        stale
    }
}

/// The wheel as a box reads it. Shift turns a vertical wheel horizontal and a
/// horizontal one vertical, swapping the axes as Slint's Flickable does,
/// except on macOS, where the platform reports a shifted wheel already turned.
pub(super) fn wheel_axes(wheel: [f32; 2], modifiers: UiActionModifiers, macos: bool) -> [f32; 2] {
    if modifiers.contains(UiActionModifiers::SHIFT) && !macos {
        [wheel[1], wheel[0]]
    } else {
        wheel
    }
}

/// The bar under `position`, accounting for popups drawn over its box.
pub(super) fn bar_at(state: &MountedUiInstance, position: [f32; 2]) -> Option<scroll::bar::BarHit> {
    scroll::bar::hit(state.scroll_view(), state.root(), position).filter(|hit| !covered(state, position, hit.node))
}

/// Whether an open popup stands over `position` in front of the box `node`
/// whose bar is there. A popup is drawn over the document, so where it covers
/// the bar of a box outside it, the pointer is on the popup, not on the bar.
fn covered(state: &MountedUiInstance, position: [f32; 2], node: u32) -> bool {
    let view = state.view();
    acacia_ui_mount::systems::hit_test::hit_test_canvas_at(state, position).is_some_and(|top| {
        state.popups.iter().any(|popup| {
            super::focus::contains(view, popup.node, top) && !super::focus::contains(view, popup.node, node)
        })
    })
}

#[cfg(test)]
#[path = "tests/lib/scrolling/mod.rs"]
mod tests;
