//! Which element each pointer is bound to while it is pressed.
//!
//! A pointer that presses on an element is that element's until it lifts,
//! wherever it travels in between. The movement it reports, the release that
//! ends it, the shape the window takes, the slider it drags and the selection
//! it sweeps are all addressed to the element that captured it rather than to
//! whatever the pointer has since moved over, so an interaction survives the
//! pointer leaving the element that started it.
//!
//! Capture is per pointer rather than per canvas: two contacts on one window
//! hold two elements at once, on two different canvases if that is where they
//! landed, and neither is offered to a canvas that merely happens to lie under
//! the path the pointer travels.

use std::collections::BTreeMap;

use acacia_core::Entity;
use acacia_ui_api::{UiElementId, UiPointerButton, UiPointerId};
use acacia_window::WindowId;

use super::*;

/// The element every pressed pointer is bound to, keyed by the window the
/// pointer arrived on and the pointer itself.
///
/// Pointers on different windows never collide here even when a platform
/// numbers each window's contacts from zero, because the window is half of
/// the key.
#[derive(Debug, Default)]
pub struct UIPointerCapture {
    held: BTreeMap<(WindowId, UiPointerId), Capture>,
}

impl acacia_ecs::Resource for UIPointerCapture {}

/// The element one pointer is bound to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Capture {
    /// The canvas the element belongs to.
    pub(super) canvas: Entity,
    /// The element itself, as a node index into that canvas.
    pub(super) node: u32,
    element: UiElementId,
    disclosure: bool,
    /// The button whose release asks for a context menu, when the press
    /// asked for one.
    menu: Option<UiPointerButton>,
    /// Where the press went down, in logical window units.
    origin: [f32; 2],
    /// The pointer has since travelled past the drag slop from `origin`, so
    /// its release asks for no context menu wherever it lets go.
    travelled: bool,
    /// A pan or pinch took the press over. The pointer stays this canvas's
    /// until it lifts, but its press is over: nothing addresses the element.
    canceled: bool,
}

/// What a press asks of its release besides the element it landed on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Press {
    /// It landed on a tree row's disclosure triangle.
    pub(super) disclosure: bool,
    /// The button whose release asks for a context menu, when the press
    /// asked for one.
    pub(super) menu: Option<UiPointerButton>,
}

impl UIPointerCapture {
    /// A world where nothing is being pressed.
    pub fn new() -> Self {
        Self::default()
    }

    /// What every pointer bound on `window` is holding: the pointer, the canvas
    /// it pressed on, and the element it is bound to there. A press a gesture
    /// took over holds nothing.
    pub fn bound_on(&self, window: WindowId) -> impl Iterator<Item = (UiPointerId, Entity, u32)> + '_ {
        self.held
            .iter()
            .filter(move |((held_on, _), capture)| *held_on == window && !capture.canceled)
            .map(|((_, pointer), capture)| (*pointer, capture.canvas, capture.node))
    }

    /// Bind the pointer `frame` pressed with on `window` to `node` on
    /// `canvas`, where it went down. A second press without an intervening
    /// release restates the binding rather than stacking one.
    pub(super) fn take(
        &mut self,
        window: WindowId,
        frame: &UiInputPointerFrame,
        canvas: Entity,
        node: u32,
        element: UiElementId,
        press: Press,
    ) {
        self.held.insert(
            (window, frame.pointer),
            Capture {
                canvas,
                node,
                element,
                disclosure: press.disclosure,
                menu: press.menu,
                origin: frame.position,
                travelled: false,
                canceled: false,
            },
        );
    }

    /// Follow every pointer bound on `window` to where `pointers` puts it. A
    /// press that travels past the drag slop from where it went down is a
    /// drag of the pointer, not a request for a context menu, even when it
    /// comes back before it lifts.
    pub(super) fn travel(&mut self, window: WindowId, pointers: &[UiInputPointerFrame]) {
        for frame in pointers {
            if let Some(capture) = self.held.get_mut(&(window, frame.pointer)) {
                let [x, y] = [
                    frame.position[0] - capture.origin[0],
                    frame.position[1] - capture.origin[1],
                ];
                capture.travelled |= x.hypot(y) > super::drag::DRAG_SLOP;
            }
        }
    }

    /// The button the press `pointer` holds on `canvas` asks for a context
    /// menu with, and whether the pointer has stayed within the drag slop of
    /// where it went down. A press a gesture took over asks for nothing.
    pub(super) fn menu_on(
        &self,
        window: WindowId,
        pointer: UiPointerId,
        canvas: Entity,
    ) -> Option<(UiPointerButton, bool)> {
        let capture = self
            .held
            .get(&(window, pointer))
            .filter(|capture| capture.canvas == canvas && !capture.canceled)?;
        Some((capture.menu?, !capture.travelled))
    }

    /// Whether the press `pointer` holds on `canvas` asked for a context menu
    /// with the primary button, as a Control-click does on macOS, so that its
    /// release is that request rather than a click.
    pub(super) fn asks_instead_of_clicking(&self, window: WindowId, pointer: UiPointerId, canvas: Entity) -> bool {
        self.menu_on(window, pointer, canvas)
            .is_some_and(|(button, _)| button == UiPointerButton::Primary)
    }

    /// End the press `pointer` holds on `window` without letting the pointer
    /// go: it stays bound to its canvas until it lifts, and the element it
    /// pressed hears nothing more from it.
    pub(super) fn cancel(&mut self, window: WindowId, pointer: UiPointerId) {
        if let Some(capture) = self.held.get_mut(&(window, pointer)) {
            capture.canceled = true;
        }
    }

    pub(super) fn disclosure_on(&self, window: WindowId, pointer: UiPointerId, canvas: Entity) -> bool {
        self.held
            .get(&(window, pointer))
            .is_some_and(|capture| capture.canvas == canvas && capture.disclosure && !capture.canceled)
    }

    /// The element `pointer` is bound to on `canvas`, where `canvas` is the one
    /// that captured it, while its press lasts.
    pub(super) fn node_on(&self, window: WindowId, pointer: UiPointerId, canvas: Entity) -> Option<u32> {
        self.held
            .get(&(window, pointer))
            .filter(|capture| capture.canvas == canvas && !capture.canceled)
            .map(|capture| capture.node)
    }

    /// The canvas `pointer` on `window` is bound to, if it is bound to one.
    pub(super) fn canvas_holding(&self, window: WindowId, pointer: UiPointerId) -> Option<Entity> {
        self.held.get(&(window, pointer)).map(|capture| capture.canvas)
    }

    /// Whether `pointer` is bound to a canvas other than `canvas`, and so is
    /// not `canvas`'s to route this frame however near it passes.
    pub(super) fn is_bound_elsewhere(&self, window: WindowId, pointer: UiPointerId, canvas: Entity) -> bool {
        self.held
            .get(&(window, pointer))
            .is_some_and(|capture| capture.canvas != canvas)
    }

    /// Let go of every binding `keep` does not vouch for.
    pub(super) fn retain(&mut self, mut keep: impl FnMut(WindowId, UiPointerId, Capture) -> bool) {
        self.held
            .retain(|&(window, pointer), capture| keep(window, pointer, *capture));
    }
}

pub(super) fn release_stale(world: &mut World) {
    let resources = world.resources();
    let Some(store) = resources.borrow::<UIDocumentStore>() else {
        return;
    };
    let Some(mut captures) = resources.borrow_mut::<UIPointerCapture>() else {
        return;
    };
    captures.retain(|window, _, capture| {
        store
            .get(capture.canvas)
            .is_some_and(|state| state.target_window == window && state.resolve(capture.element) == Ok(capture.node))
    });
}

/// Let go of every pointer whose press has ended.
///
/// A capture is held while the window still reports its pointer holding a
/// button, the canvas it was taken on is still mounted, and the element still
/// accepts input. A pointer that lifts, one the window stopped reporting at
/// all, a canvas that was unmounted and a control that was disabled mid-press
/// end a capture after routing, so a normal release still reaches its holder.
/// Window focus loss cancels captures before routing its synthetic releases.
///
/// `held` names, for every window routed this frame, the pointers it still
/// reports holding a button. A window missing from it reported nothing at all,
/// so nothing on it is being pressed.
pub(super) fn release_spent(world: &mut World, held: &[(WindowId, &[UiPointerId])]) {
    let resources = world.resources();
    let Some(store) = resources.borrow::<UIDocumentStore>() else {
        return;
    };
    let Some(mut captures) = resources.borrow_mut::<UIPointerCapture>() else {
        return;
    };
    captures.retain(|window, pointer, capture| {
        held.iter()
            .find(|(routed, _)| *routed == window)
            .is_some_and(|(_, pointers)| pointers.contains(&pointer))
            && store
                .get(capture.canvas)
                .is_some_and(|state| state.target_window == window && node_accepts_input(state, capture.node))
    });
}

#[cfg(test)]
#[path = "tests/lib/capture.rs"]
mod tests;
