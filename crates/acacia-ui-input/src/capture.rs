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
use acacia_ui_api::{UiElementId, UiPointerId};
use acacia_window::WindowId;

use super::*;

/// The element every pressed pointer is bound to, keyed by the window the
/// pointer arrived on and the pointer itself.
///
/// Pointers on different windows never collide here even when a platform
/// numbers each window's contacts from zero, because the window is half of
/// the key.
#[derive(Debug, Default)]
pub struct UiPointerCapture {
    held: BTreeMap<(WindowId, UiPointerId), Capture>,
}

impl acacia_ecs::Resource for UiPointerCapture {}

/// The element one pointer is bound to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Capture {
    /// The canvas the element belongs to.
    pub(super) canvas: Entity,
    /// The element itself, as a node index into that canvas.
    pub(super) node: u32,
    element: UiElementId,
    disclosure: bool,
    /// A pan or pinch took the press over. The pointer stays this canvas's
    /// until it lifts, but its press is over: nothing addresses the element.
    canceled: bool,
}

impl UiPointerCapture {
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

    /// Bind `pointer` on `window` to `node` on `canvas`. A second press without
    /// an intervening release restates the binding rather than stacking one.
    pub(super) fn take(
        &mut self,
        window: WindowId,
        pointer: UiPointerId,
        canvas: Entity,
        node: u32,
        element: UiElementId,
        disclosure: bool,
    ) {
        self.held.insert(
            (window, pointer),
            Capture {
                canvas,
                node,
                element,
                disclosure,
                canceled: false,
            },
        );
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
    let Some(store) = resources.borrow::<UiDocumentStore>() else {
        return;
    };
    let Some(mut captures) = resources.borrow_mut::<UiPointerCapture>() else {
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
    let Some(store) = resources.borrow::<UiDocumentStore>() else {
        return;
    };
    let Some(mut captures) = resources.borrow_mut::<UiPointerCapture>() else {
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
