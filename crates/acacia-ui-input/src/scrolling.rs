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

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UIActionModifiers, UIPointerButton, UIPointerId};
use acacia_ui_controls::StepOp;
use acacia_window::WindowId;

use acacia_ui_mount::action_events::UIActionSink;
use acacia_ui_mount::ecs_dom::UIWorldViews;
use acacia_ui_mount::mounted::{MountedUIInstance, UIDocumentStore};

use super::scroll;
use super::scroll::wheel::Reach;
use super::{ControlKind, control_kind};
use super::{UIInputPointerFrame, UIInputPointerStep};
use acacia_ui_mount::systems::push_scroll;
use acacia_ui_mount::systems::window_hit::{UICanvasTarget, UIModalReach, canvas_target_at};

/// What the wheel moved on hosts the routing pass has not reached yet, by
/// canvas. A host comes after the canvases mounted in it, and publishes what
/// its boxes took on its own turn.
pub(super) type Carried = HashMap<Entity, Vec<(Entity, [f32; 2])>>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Panned {
    #[default]
    Nothing,
    Moved(Entity, [f32; 2]),
    Lifted,
    Resting,
}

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
    pub(super) fn target(&self) -> Entity {
        self.reach[0].node
    }
}

/// What one canvas's frame does to the boxes on it that scroll.
pub(super) struct Scrolling<'a> {
    /// What the window's popups leave reachable, and the canvas this is: a bar
    /// is drawn by its box, so a modal popup keeps a pointer off the bar
    /// exactly as off the box.
    modal: &'a UIModalReach,
    canvas: Entity,
    /// What each pointer, in the order the frame reports them, is over on a
    /// scrollbar.
    bars: Vec<Option<scroll::bar::BarHit>>,
    /// The element each pointer on no bar is over, read by the hit test that
    /// read `bars`.
    elements: Vec<Option<Entity>>,
    /// Every box this canvas scrolled this frame, and the pixels each took.
    moved: Vec<(Entity, [f32; 2])>,
    /// How many of `moved` the pointers were last hit tested after.
    seen: usize,
    /// Whether the wheel moved a box on a host, which moves this canvas
    /// under its pointers after they were read.
    moved_host: bool,
}

impl<'a> Scrolling<'a> {
    /// Carry every box the wheel set moving to where it has reached at `now`,
    /// take what the wheel already moved here from `carried`, then read what
    /// every pointer on `canvas` is over on a bar it can reach past `modal`,
    /// from where each pointer is in canvas space.
    pub(super) fn read(
        world: &mut World,
        state: &mut MountedUIInstance,
        positions: &[Option<[f32; 2]>],
        modal: &'a UIModalReach,
        canvas: Entity,
        carried: &mut Carried,
        now: f64,
    ) -> Self {
        let mut moved = scroll::wheel::tick(world, canvas, state, now);
        moved.extend(carried.remove(&canvas).into_iter().flatten());
        let mut scrolling = Self {
            modal,
            canvas,
            bars: Vec::new(),
            elements: Vec::new(),
            seen: moved.len(),
            moved,
            moved_host: false,
        };
        scrolling.land(world, state, positions);
        scrolling
    }

    /// Hit test every pointer once, at its position in canvas space: the bar
    /// it is over of those it can reach, or else the element.
    fn land(&mut self, world: &World, state: &MountedUIInstance, positions: &[Option<[f32; 2]>]) {
        self.bars.clear();
        self.elements.clear();
        for position in positions {
            let target =
                position.and_then(|position| canvas_target_at(world, state, self.canvas, position, self.modal));
            let (bar, element) = match target {
                Some(UICanvasTarget::Scrollbar(hit)) => (Some(*hit), None),
                Some(UICanvasTarget::Element(node)) => (None, Some(node)),
                None => (None, None),
            };
            self.bars.push(bar);
            self.elements.push(element);
        }
    }

    /// How many pointers were last hit tested: every one the canvas was given
    /// a position for, reachable or not.
    pub(super) fn landed(&self) -> usize {
        self.elements.len()
    }

    /// The element the pointer at `index` was over when the pointers were
    /// last hit tested, or `None` for one over a bar or over nothing.
    pub(super) fn element(&self, index: usize) -> Option<Entity> {
        self.elements.get(index).copied().flatten()
    }

    /// Whether the pointer at `index` belongs to a bar rather than to the
    /// document: it is on one, or it is still holding one after travelling off
    /// it. Such a pointer is over nothing, so it presses nothing, focuses
    /// nothing, clicks nothing and drags nothing.
    pub(super) fn takes(&self, state: &MountedUIInstance, index: usize, pointer: UIPointerId) -> bool {
        self.bars[index].is_some() || state.scrollbar_grab.is_some_and(|grab| grab.pointer == pointer)
    }

    /// Where the primary pointer's wheel reports go: the bar it is on, or
    /// else the element in `targets`, and after either the element each of
    /// `hosts` holds this canvas at, outwards.
    pub(super) fn aim(
        &self,
        pointers: &UIInputPointerStep,
        targets: &[Option<Entity>],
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
    /// pointer was found over stale: [`Self::reread`] hit tests them again.
    pub(super) fn wheel(
        &mut self,
        world: &mut World,
        aim: Option<Aim>,
        carried: &mut Carried,
        pointers: &UIInputPointerStep,
        modifiers: UIActionModifiers,
        now: f64,
    ) -> bool {
        let (Some(aim), false) = (aim, pointers.wheels.is_empty()) else {
            return false;
        };
        for host in &aim.reach[1..] {
            if let Some(ticked) = UIDocumentStore::with_instance_mut(world, host.canvas, |world, state| {
                scroll::wheel::tick(world, host.canvas, state, now)
            }) {
                carried.entry(host.canvas).or_default().extend(ticked);
            }
        }
        let before = self.moved.len();
        for wheel in &pointers.wheels {
            let turn = scroll::wheel::WheelTurn {
                phase: match wheel.phase {
                    super::UIInputWheelPhase::Started => acacia_window::WindowWheelPhase::Started,
                    super::UIInputWheelPhase::Moved => acacia_window::WindowWheelPhase::Moved,
                    super::UIInputWheelPhase::Ended => acacia_window::WindowWheelPhase::Ended,
                    super::UIInputWheelPhase::Cancelled => acacia_window::WindowWheelPhase::Cancelled,
                },
                travel: wheel.travel,
            };
            let swapped = wheel_axes(turn.travel, modifiers, cfg!(target_os = "macos"));
            let turned = scroll::wheel::turn(world, &aim.reach, aim.bar, turn, swapped, now);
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

    /// Hit test the pointers again once the wheel has moved a box on this
    /// canvas.
    pub(super) fn reread(&mut self, world: &World, state: &MountedUIInstance, positions: &[Option<[f32; 2]>]) {
        self.land(world, state, positions);
        self.seen = self.moved.len();
    }

    /// Act on what one pointer does to a bar: a press takes hold of its thumb
    /// or pages the track, and dragging a held thumb moves the box. The hold
    /// ends with the button, wherever the pointer has travelled to.
    pub(super) fn bar(
        &mut self,
        world: &mut World,
        state: &mut MountedUIInstance,
        pointer: &UIInputPointerFrame,
        index: usize,
        position: Option<[f32; 2]>,
    ) {
        let hit = self.bars.get(index).copied().flatten();
        if !pointer.any_held
            && let Some(grab) = state.scrollbar_grab
            && grab.pointer == pointer.pointer
        {
            state.scrollbar_grab = None;
        }
        let Some(position) = position else {
            return;
        };
        let held = state
            .scrollbar_grab
            .filter(|grab| grab.pointer == pointer.pointer && pointer.any_held);
        let moved = match (pointer.down, hit, held) {
            (Some(button), Some(hit), _) => scroll::bar::press(world, state, pointer.pointer, button, hit, position),
            (None, _, Some(grab)) => scroll::bar::drag(world, state, grab, position),
            _ => None,
        };
        self.moved.extend(moved);
    }

    /// Draw hovered the bar the pointer at `index` is holding, or else the one
    /// it is on, and every other bar at rest.
    pub(super) fn hover(&self, world: &mut World, state: &mut MountedUIInstance, index: usize) {
        let hovered = state.scrollbar_grab.map(|grab| (grab.node, grab.hover())).or_else(|| {
            let hit = self.bars.get(index).copied().flatten()?;
            Some((hit.node, hit.hover()))
        });
        scroll::bar::hover(world, state, hovered);
    }

    /// The box whose scrollbar `pointer` is holding or hovering, so its owner
    /// keeps `:hover` while the pointer is on its bar.
    pub(super) fn owner_hover(&self, state: &MountedUIInstance, index: usize, pointer: UIPointerId) -> Option<Entity> {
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
    pub(super) fn owners(&self, targets: &[Option<Entity>]) -> Vec<Option<Entity>> {
        targets
            .iter()
            .enumerate()
            .map(|(index, &target)| self.bars.get(index).copied().flatten().map(|hit| hit.node).or(target))
            .collect()
    }

    /// Stop every box holding `over` where the wheel had it gliding, when the
    /// primary button presses there, the way a press stops Slint's Flickable.
    pub(super) fn press(
        &self,
        world: &mut World,
        state: &mut MountedUIInstance,
        pointer: &UIInputPointerFrame,
        over: Option<Entity>,
    ) {
        if let (Some(UIPointerButton::Primary), Some(over)) = (pointer.down, over) {
            scroll::wheel::stop(world, self.canvas, state, over);
        }
    }

    /// Move the box the focused element sits in the way a stepping key asks,
    /// so a page or a jump to either end moves what is on screen.
    ///
    /// The keys a box takes are the ones the focused control did not: a slider
    /// steps itself first. Nothing happens where focus sits in no box that
    /// scrolls.
    pub(super) fn keys(&mut self, world: &mut World, state: &mut MountedUIInstance, op: Option<StepOp>) {
        let (Some(op), Some(focused)) = (op, state.focused_node) else {
            return;
        };
        let stepped_control = {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            matches!(
                control_kind(view, focused),
                Some(
                    ControlKind::SplitView
                        | ControlKind::Tab
                        | ControlKind::Slider
                        | ControlKind::Radio
                        | ControlKind::TextInput
                        | ControlKind::Select
                        | ControlKind::Option
                )
            ) && !view.is_disabled(focused)
                || super::picker::claims_arrows(view, focused)
        };
        if !stepped_control {
            self.moved.extend(scroll::step(world, state, focused, op));
        }
    }

    /// Move the box a pan drags by the pixels the contact dragged the content.
    /// Each box it moves holds the pan until it ends, and lifting the finger
    /// at `now` flings the boxes it was still moving.
    pub(super) fn pan(&mut self, world: &mut World, state: &mut MountedUIInstance, panned: Panned, now: f64) {
        match panned {
            Panned::Moved(node, travel) => {
                let moved = scroll::travel(world, state, node, travel);
                scroll::wheel::touch::follow(world, state, &moved, now);
                let _ = scroll::wheel::flush_pending(world, self.canvas, state);
                self.moved.extend(moved);
            }
            Panned::Resting => {}
            Panned::Lifted => scroll::wheel::touch::release(world, self.canvas, state, true, now),
            Panned::Nothing => scroll::wheel::touch::release(world, self.canvas, state, false, now),
        }
    }

    /// Publish what each box took, once the frame has asked everything it is
    /// going to ask, and say whether content moved under a pointer after the
    /// frame last read what the pointer is over. A box that lays its rows out
    /// as they come into view counts whenever it moved, because the rows it
    /// moved to have no place until layout runs.
    pub(super) fn publish(
        self,
        world: &World,
        state: &mut MountedUIInstance,
        mut stream: Option<&mut UIActionSink<'_>>,
        canvas: Entity,
        window: WindowId,
        modifiers: UIActionModifiers,
    ) -> bool {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let stale = self.moved_host
            || self.moved.len() > self.seen
            || self.moved.iter().any(|&(node, _)| view.virtual_extent(node).is_some());
        for (node, delta) in self.moved {
            push_scroll(
                world,
                stream.as_deref_mut(),
                canvas,
                state,
                node,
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
pub(super) fn wheel_axes(wheel: [f32; 2], modifiers: UIActionModifiers, macos: bool) -> [f32; 2] {
    if modifiers.contains(UIActionModifiers::SHIFT) && !macos {
        [wheel[1], wheel[0]]
    } else {
        wheel
    }
}

#[cfg(test)]
#[path = "tests/lib/scrolling/mod.rs"]
mod tests;
