//! Where the pointers are on each canvas of a window, mounted ones included.
//!
//! A mounted canvas is drawn inside its host at its element, so a pointer
//! reaches it through its host: inside the element's content box, where the
//! host's own hit test lands on the element or on what it holds, and so
//! nowhere a later box or a popup of the host is drawn over it. Its popups are
//! drawn over the whole window instead, so a pointer on one reaches it
//! wherever it is. A pointer that reaches a mounted canvas is over nothing on
//! its hosts, the way a pointer over a nested browsing context has left its
//! parent document. A pointer a canvas holds stays that canvas's wherever it
//! travels until it lifts.

use acacia_core::Entity;

use super::frame::{PointerFrame, PointerFrames};
use super::hit_test::on_open_popup;
use super::*;

/// Where every pointer is on each canvas of one window, in that canvas's own
/// space, and `None` where the canvas does not see it.
pub(super) struct Pointing {
    positions: HashMap<Entity, Vec<Option<[f32; 2]>>>,
}

impl Pointing {
    /// Read where `pointers` are on `canvases`, which run from the front of
    /// `window` backwards with every mounted canvas just ahead of its host.
    ///
    /// A world-space canvas is reached by a raycast that reads the world, and
    /// a mounted one through its host's document; routing borrows the store
    /// out of the world, so both are read before it does.
    pub(super) fn read(
        world: &World,
        frame_context: &UiFrameContext,
        window: WindowId,
        pointers: &PointerFrames,
        canvases: &[Entity],
    ) -> Self {
        let mut positions = world_space_pointer_positions(world, frame_context, pointers, canvases);
        let (Some(store), Some(captures)) = (
            world.get_resource::<UiDocumentStore>(),
            world.get_resource::<UiPointerCapture>(),
        ) else {
            return Self { positions };
        };
        let count = pointers.all().len();
        // Which pointers reached each canvas, and which of those a canvas
        // mounted in it took.
        let mut reached: HashMap<Entity, Vec<bool>> = HashMap::new();
        let mut taken: HashMap<Entity, Vec<bool>> = HashMap::new();
        // Backwards, every host is read before what is mounted in it.
        for &entity in canvases.iter().rev() {
            let Some(state) = store.get(entity) else {
                continue;
            };
            let Some(mount) = state.mount else {
                if state.render_mode != crate::canvas::RenderMode::WorldSpace {
                    let read = canvas_pointer_positions(state, frame_context, pointers, None);
                    positions.insert(entity, read);
                }
                reached.insert(entity, vec![true; count]);
                continue;
            };
            let host = mount.target.host;
            let mut mine = vec![None; count];
            let mut reaches = vec![false; count];
            let from_host = mount.placement.and_then(|placement| {
                Some((placement, placement.to_host.inverse()?, store.get(host)?))
            });
            if let Some((placement, from_host, host_state)) = from_host {
                let at_host = positions.get(&host).cloned().unwrap_or_default();
                let host_reached = reached.get(&host).cloned().unwrap_or_default();
                for (index, frame) in pointers.all().iter().enumerate() {
                    let Some(at) = at_host.get(index).copied().flatten() else {
                        continue;
                    };
                    let position = from_host.apply(at);
                    mine[index] = Some(position);
                    let [width, height] = placement.size;
                    let in_box = host_reached.get(index) == Some(&true)
                        && (0.0..=width).contains(&position[0])
                        && (0.0..=height).contains(&position[1])
                        && shows(host_state, at, placement.node);
                    reaches[index] = holds(&captures, window, frame, entity, state)
                        || (!captures.is_bound_elsewhere(window, frame.pointer, entity)
                            && !holds(&captures, window, frame, host, host_state)
                            && (in_box || on_open_popup(state, position)));
                }
            }
            // What a canvas takes, every canvas it is mounted in loses: a popup
            // is drawn over the window, so it can be outside its host's box
            // and over a host further out.
            let mut outer = Some(host);
            for _ in 0..canvases.len() {
                let Some(current) = outer else {
                    break;
                };
                let took = taken.entry(current).or_insert_with(|| vec![false; count]);
                for (took, &reach) in took.iter_mut().zip(&reaches) {
                    *took |= reach;
                }
                outer = store
                    .get(current)
                    .and_then(|state| state.mount)
                    .map(|mount| mount.target.host);
            }
            positions.insert(entity, mine);
            reached.insert(entity, reaches);
        }
        // A canvas sees a pointer that reached it and that nothing mounted in
        // it took.
        for (entity, list) in &mut positions {
            let reached = reached.get(entity);
            let taken = taken.get(entity);
            for (index, position) in list.iter_mut().enumerate() {
                let sees = reached.is_some_and(|reached| reached.get(index) == Some(&true))
                    && !taken.is_some_and(|taken| taken.get(index) == Some(&true));
                if !sees {
                    *position = None;
                }
            }
        }
        Self { positions }
    }

    /// Where every pointer is on `canvas`, in the order the frame reports
    /// them.
    pub(super) fn positions(&self, canvas: Entity) -> Vec<Option<[f32; 2]>> {
        self.positions.get(&canvas).cloned().unwrap_or_default()
    }
}

/// Whether `canvas` holds the pointer `frame` reports: an element of it took
/// the press, or one of its scrollbars is being dragged by it.
fn holds(
    captures: &UiPointerCapture,
    window: WindowId,
    frame: &PointerFrame,
    canvas: Entity,
    state: &MountedUiInstance,
) -> bool {
    captures.node_on(window, frame.pointer, canvas).is_some()
        || state
            .scrollbar_grab
            .is_some_and(|grab| grab.pointer == frame.pointer)
}

/// Whether `host`, at `at` in its own space, is pointing at `node` or at
/// something `node` holds, rather than at a box or a popup drawn over it.
fn shows(host: &MountedUiInstance, at: [f32; 2], node: u32) -> bool {
    let view = host.view();
    let mut walked = hit_test_canvas_at(host, at);
    while let Some(current) = walked {
        if current == node {
            return true;
        }
        if view.is_open_popup(current) {
            return false;
        }
        walked = view.parent(current);
    }
    false
}
