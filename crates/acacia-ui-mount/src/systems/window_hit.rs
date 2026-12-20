//! What a point on a window reaches, across every canvas the window holds.
//!
//! Input routing, the test host and a script's window hit test read one rule:
//!
//! 1. Canvases are met in the window's
//!    [`routing_order`](super::mount::routing_order): the topmost first,
//!    and a canvas mounted at an element just ahead of the host it is drawn in.
//! 2. A canvas the window holds sees every point on it.
//! 3. A mounted canvas is drawn inside its host at its element, so a point
//!    reaches it through its host: inside the element's content box, where the
//!    host's own hit test lands on the element or on what it holds, and so
//!    nowhere a later box, a scrollbar or a popup of the host is drawn over it.
//!    Its own popups are drawn over the whole window, so a point on one reaches
//!    it wherever it is. Where a point reaches several mounted canvases under
//!    one window canvas -- mounted at one element, at nested elements, or one's
//!    popup over another's box -- the one drawn highest takes it, the way the
//!    topmost of overlapping elements does, and one holding the pointer takes
//!    it above them all. Every other canvas under that window canvas, the
//!    window canvas included, sees nothing of it; the hosts learn that their
//!    element holds it through [`UIWindowPointing::hosts`].
//! 4. On a canvas that sees the point, a scrollbar stands in front of the
//!    content of its box, and boxes are hit where they are drawn. While a
//!    modal popup is up, only it and what was opened over it can be reached.
//! 5. A press lands on the first canvas, in that order, where it reaches
//!    something: [`hit_test_window`].

use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::UIPointerId;
use acacia_window::WindowId;

use super::focus;
use super::hit_test::{
    canvas_pointer_position, hit_test_canvas_at, on_open_popup, world_space_canvas_position,
    world_space_canvas_ray_position,
};
use super::layout::screen_camera_viewport_for_state;
use super::mount::store_routing_order;
use super::scroll;
use super::scroll::wheel::Reach;
use super::{UIFrameContext, ui_frame_context};
use crate::canvas::RenderMode;
use crate::mounted::{MountedDom, MountedUIInstance, UIDocumentStore};
use crate::popup::OpenPopup;

/// Minimal pointer location sample consumed by window hit-testing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIPointerSample {
    pub pointer: UIPointerId,
    pub position: [f32; 2],
    pub ray: Option<([f32; 3], [f32; 3])>,
    pub away: bool,
}

/// What a point on a canvas lands on: a scrollbar of a box, or an element.
#[derive(Clone, Debug, PartialEq)]
pub enum UICanvasTarget {
    Element(u32),
    Scrollbar(Box<scroll::bar::BarHit>),
}

/// What a press at a point on a window lands on, and where that point is in
/// the space of the canvas it lands on.
#[derive(Clone, Debug, PartialEq)]
pub struct UIWindowHit {
    pub canvas: Entity,
    pub target: UICanvasTarget,
    pub position: [f32; 2],
}

/// What a press at `window_position`, in logical pixels of `window`, lands on
/// among the canvases of `store`.
///
/// The pointer pressing is taken to hold nothing yet. `None` when nothing the
/// window holds takes a press there: no canvas, nothing drawn, only what a
/// modal popup keeps out of reach, or a point that is not a number.
pub fn hit_test_window(
    world: &World,
    store: &UIDocumentStore,
    window: WindowId,
    window_position: [f32; 2],
) -> Option<UIWindowHit> {
    if !window_position.iter().all(|value| value.is_finite()) {
        return None;
    }
    let canvases = window_canvases(store, window)?;
    let pointer = UIPointerSample {
        pointer: UIPointerId::new(1),
        position: window_position,
        ray: None,
        away: false,
    };
    let pointing = UIWindowPointing::read(world, &ui_frame_context(world), store, &canvases, &[pointer], |_| None);
    let modal = UIModalReach::read(store, &canvases);
    canvases.iter().find_map(|&canvas| {
        let position = pointing.position(canvas, 0)?;
        let target = canvas_target_at(store.get(canvas)?, canvas, position, &modal)?;
        Some(UIWindowHit {
            canvas,
            target,
            position,
        })
    })
}

/// The canvases `window` holds among those of `store`, in the order a pointer
/// meets them, or `None` when it holds none.
pub(crate) fn window_canvases(store: &UIDocumentStore, window: WindowId) -> Option<Vec<Entity>> {
    store_routing_order(store)
        .into_iter()
        .find_map(|(routed, canvases)| (routed == window).then_some(canvases))
}

/// What a pointer at `position`, in the space of `canvas`, lands on there: a
/// scrollbar it can reach, or else the topmost box drawn there that takes a
/// pointer, so long as `modal` lets it be reached.
pub fn canvas_target_at(
    state: &MountedUIInstance,
    canvas: Entity,
    position: [f32; 2],
    modal: &UIModalReach,
) -> Option<UICanvasTarget> {
    let view = state.view();
    if let Some(bar) = bar_at(state, position).filter(|bar| modal.reaches(view, canvas, bar.node)) {
        return Some(UICanvasTarget::Scrollbar(Box::new(bar)));
    }
    hit_test_canvas_at(state, position)
        .filter(|&node| modal.reaches(view, canvas, node))
        .map(UICanvasTarget::Element)
}

/// The popups up on a window, in the order a pointer meets them.
///
/// `canvases` runs from the front of the window backwards and a canvas's own
/// layer runs from the back forwards, so reading the second one backwards puts
/// the whole window into a single front-to-back order. A popup inside a subtree
/// the author has taken away is no part of it: the walks that would have drawn
/// it stop above it, so nothing can be pointing at it either.
pub fn window_popups<'a>(
    store: &'a UIDocumentStore,
    canvases: &'a [Entity],
) -> impl Iterator<Item = (Entity, &'a MountedUIInstance, &'a OpenPopup)> + 'a {
    canvases
        .iter()
        .filter_map(move |&canvas| store.get(canvas).map(|state| (canvas, state)))
        .flat_map(|(canvas, state)| {
            let view = state.view();
            state
                .popups
                .iter()
                .rev()
                .filter(move |popup| view.is_displayed(popup.node))
                .map(move |popup| (canvas, state, popup))
        })
}

/// What a pointer can reach on a window while a modal popup is up there.
///
/// With no modal popup up a pointer reaches what it is over. With one up it
/// reaches that popup, and everything opened over that popup, and nothing else
/// at all -- a menu opened from inside a dialog is over the dialog in this
/// order, and a dialog does not keep the pointer out of what it opened itself.
#[derive(Clone, Debug, Default)]
pub struct UIModalReach {
    /// The popups from the front of the window back to the frontmost modal
    /// one, by canvas and node, or `None` while no modal popup is up.
    open: Option<Vec<(Entity, u32)>>,
}

impl UIModalReach {
    /// Read what the popups up on the window of `canvases` leave reachable.
    pub fn read(store: &UIDocumentStore, canvases: &[Entity]) -> Self {
        let mut open = Vec::new();
        for (canvas, _, popup) in window_popups(store, canvases) {
            open.push((canvas, popup.node));
            if popup.behavior.modal {
                return Self { open: Some(open) };
            }
        }
        Self { open: None }
    }

    /// Whether a pointer over `node` of `canvas`, whose tree `view` is, reaches
    /// it.
    pub fn reaches(&self, view: MountedDom<'_>, canvas: Entity, node: u32) -> bool {
        self.open.as_ref().is_none_or(|open| {
            open.iter()
                .any(|&(owner, popup)| owner == canvas && focus::contains(view, popup, node))
        })
    }
}

/// Where every pointer is on each canvas of one window, in that canvas's own
/// space, and `None` where the canvas does not see it.
#[derive(Debug, Default)]
pub struct UIWindowPointing {
    positions: HashMap<Entity, Vec<Option<[f32; 2]>>>,
    /// For each mounted canvas, the hosts each pointer on it is seen through,
    /// innermost first: the element it is mounted at there, and where the
    /// pointer is in that host's space.
    hosts: HashMap<Entity, Vec<Vec<Reach>>>,
}

impl UIWindowPointing {
    /// Read where `pointers` are on `canvases`, one window's canvases of
    /// `store` in [`routing_order`](super::mount::routing_order). `held` names
    /// the canvas a pointer's press is bound to, if it is bound to one.
    ///
    /// A world-space canvas is reached by a raycast that reads the world, and
    /// a mounted one through its host's document. The store is passed in
    /// rather than read from `world`, so a caller holding it can ask.
    pub fn read(
        world: &World,
        frame_context: &UIFrameContext,
        store: &UIDocumentStore,
        canvases: &[Entity],
        pointers: &[UIPointerSample],
        held: impl Fn(UIPointerId) -> Option<Entity>,
    ) -> Self {
        let mut positions = world_space_positions(world, frame_context, store, pointers, canvases);
        let mut reading = Reading {
            store,
            held: &held,
            pointers,
            reached: HashMap::new(),
            roots: HashMap::new(),
            tops: HashMap::new(),
        };
        // Backwards, every host is read before what is mounted in it.
        for &entity in canvases.iter().rev() {
            let Some(state) = store.get(entity) else {
                continue;
            };
            if state.mount.is_none() {
                if state.render_mode != RenderMode::WorldSpace {
                    positions.insert(entity, screen_positions(state, frame_context, pointers));
                }
                reading.reached.insert(entity, vec![true; pointers.len()]);
                reading.roots.insert(entity, entity);
                continue;
            }
            let mine = reading.mounted(&positions, entity, state);
            positions.insert(entity, mine);
        }
        let hosts = reading.hosts(&positions);
        reading.settle(&mut positions);
        Self { positions, hosts }
    }

    /// Where the pointer at `pointer`, in the order the frame reports them, is
    /// on `canvas`.
    pub fn position(&self, canvas: Entity, pointer: usize) -> Option<[f32; 2]> {
        self.positions
            .get(&canvas)
            .and_then(|positions| positions.get(pointer))
            .copied()
            .flatten()
    }

    /// Where every pointer is on `canvas`, in the order the frame reports
    /// them.
    pub fn positions(&self, canvas: Entity) -> Vec<Option<[f32; 2]>> {
        self.positions.get(&canvas).cloned().unwrap_or_default()
    }

    /// The host element whose mounted descendant is under this pointer.
    pub fn hovered_host(&self, canvas: Entity, pointer: usize) -> Option<u32> {
        self.hosts
            .values()
            .filter_map(|hosts| hosts.get(pointer))
            .flatten()
            .find(|host| host.canvas == canvas)
            .map(|host| host.node)
    }

    /// The hosts the pointer at `pointer` on the mounted canvas `canvas` is
    /// seen through, innermost first.
    pub fn hosts(&self, canvas: Entity, pointer: usize) -> &[Reach] {
        self.hosts
            .get(&canvas)
            .and_then(|hosts| hosts.get(pointer))
            .map_or(&[], Vec::as_slice)
    }
}

/// Where each pointer lands on every world-space canvas among `canvases`.
///
/// Pointers carrying an explicit ray intersect the canvas plane directly;
/// desktop and screen pointers unproject from the active camera viewport.
fn world_space_positions(
    world: &World,
    frame_context: &UIFrameContext,
    store: &UIDocumentStore,
    pointers: &[UIPointerSample],
    canvases: &[Entity],
) -> HashMap<Entity, Vec<Option<[f32; 2]>>> {
    let mut positions = HashMap::new();
    for &entity in canvases {
        let Some(state) = store.get(entity) else {
            continue;
        };
        if state.render_mode != RenderMode::WorldSpace || state.mount.is_some() {
            continue;
        }
        let read = pointers
            .iter()
            .map(|pointer| {
                if pointer.away {
                    return None;
                }
                match pointer.ray {
                    Some((origin, direction)) => world_space_canvas_ray_position(world, state, origin, direction),
                    None => world_space_canvas_position(world, state, pointer.position, &frame_context.window_sizes),
                }
            })
            .collect();
        positions.insert(entity, read);
    }
    positions
}

/// Where each pointer is in the space of the screen canvas `state`, or `None`
/// for one that is over nothing there.
fn screen_positions(
    state: &MountedUIInstance,
    frame_context: &UIFrameContext,
    pointers: &[UIPointerSample],
) -> Vec<Option<[f32; 2]>> {
    let viewport = screen_camera_viewport_for_state(state, &frame_context.camera_viewports);
    pointers
        .iter()
        .map(|pointer| {
            if pointer.away {
                return None;
            }
            canvas_pointer_position(
                state,
                pointer.position,
                &frame_context.window_sizes,
                frame_context.authoring_preview.as_ref(),
                viewport,
            )
        })
        .collect()
}

/// The bar under `position`, accounting for popups drawn over its box.
fn bar_at(state: &MountedUIInstance, position: [f32; 2]) -> Option<scroll::bar::BarHit> {
    scroll::bar::hit(state.scroll_view(), state.root(), position).filter(|hit| !covered(state, position, hit.node))
}

/// Whether an open popup stands over `position` in front of the box `node`
/// whose bar is there. A popup is drawn over the document, so where it covers
/// the bar of a box outside it, the pointer is on the popup, not on the bar.
fn covered(state: &MountedUIInstance, position: [f32; 2], node: u32) -> bool {
    let view = state.view();
    hit_test_canvas_at(state, position).is_some_and(|top| {
        state
            .popups
            .iter()
            .any(|popup| focus::contains(view, popup.node, top) && !focus::contains(view, popup.node, node))
    })
}

/// How high a mounted canvas is under a pointer that reaches it. One holding
/// the pointer is above every other. The rest are as high as the layer of
/// theirs the pointer is on was last drawn, and one never drawn is under every
/// one that was.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Drawn(Option<u32>),
    Held,
}

/// What reading one window's mounted canvases has found so far.
struct Reading<'a> {
    store: &'a UIDocumentStore,
    held: &'a dyn Fn(UIPointerId) -> Option<Entity>,
    pointers: &'a [UIPointerSample],
    /// Which pointers reached each canvas, before any was taken from it.
    reached: HashMap<Entity, Vec<bool>>,
    /// The canvas the window holds at the end of each canvas's chain of hosts.
    roots: HashMap<Entity, Entity>,
    /// Under each such canvas, the mounted canvas drawn highest of those each
    /// pointer reached.
    tops: HashMap<Entity, Vec<Option<(Rank, Entity)>>>,
}

impl Reading<'_> {
    /// Follow each pointer from the canvas drawn highest of those it reached
    /// out through every host it is seen through: inside the content box the
    /// canvas is mounted in, where the host shows the element it is mounted
    /// at.
    fn hosts(&self, positions: &HashMap<Entity, Vec<Option<[f32; 2]>>>) -> HashMap<Entity, Vec<Vec<Reach>>> {
        let mut hosts: HashMap<Entity, Vec<Vec<Reach>>> = HashMap::new();
        let count = self.pointers.len();
        let limit = self.store.iter().count();
        for tops in self.tops.values() {
            for (index, top) in tops.iter().enumerate() {
                let Some((_, top)) = *top else {
                    continue;
                };
                let mut chain = Vec::new();
                let mut current = top;
                for _ in 0..limit {
                    let Some(mount) = self.store.get(current).and_then(|state| state.mount) else {
                        break;
                    };
                    let Some(placement) = mount.placement else {
                        break;
                    };
                    let at = |entity| {
                        positions
                            .get(&entity)
                            .and_then(|positions| positions.get(index))
                            .copied()
                            .flatten()
                    };
                    let (Some(position), Some(at_host)) = (at(current), at(mount.target.host)) else {
                        break;
                    };
                    if !(0.0..=placement.size[0]).contains(&position[0])
                        || !(0.0..=placement.size[1]).contains(&position[1])
                        || !self
                            .store
                            .get(mount.target.host)
                            .is_some_and(|host| shows(host, at_host, placement.node))
                    {
                        break;
                    }
                    chain.push(Reach {
                        canvas: mount.target.host,
                        node: placement.node,
                        position: at_host,
                    });
                    current = mount.target.host;
                }
                if !chain.is_empty() {
                    hosts.entry(top).or_insert_with(|| vec![Vec::new(); count])[index] = chain;
                }
            }
        }
        hosts
    }

    /// Where every pointer is on the mounted canvas `entity`, read through its
    /// host, noting which ones reach it and how high.
    fn mounted(
        &mut self,
        positions: &HashMap<Entity, Vec<Option<[f32; 2]>>>,
        entity: Entity,
        state: &MountedUIInstance,
    ) -> Vec<Option<[f32; 2]>> {
        let count = self.pointers.len();
        let mut mine = vec![None; count];
        let mut reaches = vec![false; count];
        let Some(mount) = state.mount else {
            return mine;
        };
        let host = mount.target.host;
        let root = self.roots.get(&host).copied().unwrap_or(host);
        self.roots.insert(entity, root);
        let from_host = mount
            .placement
            .and_then(|placement| Some((placement, placement.to_host.inverse()?, self.store.get(host)?)));
        if let Some((placement, from_host, host_state)) = from_host {
            let at_host = positions.get(&host).cloned().unwrap_or_default();
            let host_reached = self.reached.get(&host).cloned().unwrap_or_default();
            let tops = self.tops.entry(root).or_insert_with(|| vec![None; count]);
            for (index, frame) in self.pointers.iter().enumerate() {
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
                let layers = mount.layers;
                let held = (self.held)(frame.pointer);
                let rank = if holds(held, frame, entity, state) {
                    Rank::Held
                } else if held.is_some_and(|canvas| canvas != entity) || holds(held, frame, host, host_state) {
                    continue;
                } else if on_open_popup(state, position) {
                    Rank::Drawn(layers.map(|layers| layers.popups))
                } else if in_box {
                    Rank::Drawn(layers.map(|layers| layers.document))
                } else {
                    continue;
                };
                reaches[index] = true;
                if tops[index].is_none_or(|(highest, _)| rank > highest) {
                    tops[index] = Some((rank, entity));
                }
            }
        }
        self.reached.insert(entity, reaches);
        mine
    }

    /// Leave each pointer with the mounted canvas drawn highest of those it
    /// reached: every other canvas under the same window canvas, that one
    /// included, sees nothing of it.
    fn settle(&self, positions: &mut HashMap<Entity, Vec<Option<[f32; 2]>>>) {
        for (entity, list) in positions {
            let reached = self.reached.get(entity);
            let tops = self.roots.get(entity).and_then(|root| self.tops.get(root));
            for (index, position) in list.iter_mut().enumerate() {
                let top = tops.and_then(|tops| tops.get(index).copied().flatten());
                let sees = reached.is_some_and(|reached| reached.get(index) == Some(&true))
                    && top.is_none_or(|(_, top)| top == *entity);
                if !sees {
                    *position = None;
                }
            }
        }
    }
}

/// Whether `canvas` holds the pointer `frame` reports, given the canvas its
/// press is bound to: an element of it took the press, or one of its
/// scrollbars is being dragged by it.
fn holds(held: Option<Entity>, frame: &UIPointerSample, canvas: Entity, state: &MountedUIInstance) -> bool {
    held == Some(canvas) || state.scrollbar_grab.is_some_and(|grab| grab.pointer == frame.pointer)
}

/// Whether `host`, at `at` in its own space, is pointing at `node` or at
/// something `node` holds, clear of boxes, scrollbars and popups drawn over it.
fn shows(host: &MountedUIInstance, at: [f32; 2], node: u32) -> bool {
    if bar_at(host, at).is_some() {
        return false;
    }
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
