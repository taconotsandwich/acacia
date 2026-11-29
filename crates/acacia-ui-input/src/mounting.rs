//! Where the pointers are on each canvas of a window, mounted ones included.
//!
//! A mounted canvas is drawn inside its host at its element, so a pointer
//! reaches it through its host: inside the element's content box, where the
//! host's own hit test lands on the element or on what it holds, and so
//! nowhere a later box or a popup of the host is drawn over it. Its popups are
//! drawn over the whole window instead, so a pointer on one reaches it
//! wherever it is. Where a pointer reaches several mounted canvases -- mounted
//! at one element, at nested elements, or one's popup over another's box --
//! the one drawn highest takes it, the way the topmost of overlapping elements
//! does. Direct input stays on that canvas, and hover reaches the elements
//! that host it as it reaches the parents of a hovered item, as does a wheel
//! none of the canvas's own boxes takes. A pointer a canvas holds stays that
//! canvas's wherever it travels until it lifts.

use acacia_core::Entity;

use super::frame::{PointerFrame, PointerFrames};
use super::scroll::wheel::Reach;
use super::*;
use acacia_ui_mount::systems::hit_test::on_open_popup;

/// Where every pointer is on each canvas of one window, in that canvas's own
/// space, and `None` where the canvas does not see it.
pub(super) struct Pointing {
    positions: HashMap<Entity, Vec<Option<[f32; 2]>>>,
    /// For each mounted canvas, the hosts each pointer on it is seen through,
    /// innermost first: the element it is mounted at there, and where the
    /// pointer is in that host's space.
    hosts: HashMap<Entity, Vec<Vec<Reach>>>,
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
            return Self {
                positions,
                hosts: HashMap::new(),
            };
        };
        let mut reading = Reading {
            store: &store,
            captures: &captures,
            window,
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
                if state.render_mode != acacia_ui_mount::canvas::RenderMode::WorldSpace {
                    let read = canvas_pointer_positions(state, frame_context, pointers, None);
                    positions.insert(entity, read);
                }
                reading
                    .reached
                    .insert(entity, vec![true; pointers.all().len()]);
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

    /// Where every pointer is on `canvas`, in the order the frame reports
    /// them.
    pub(super) fn positions(&self, canvas: Entity) -> Vec<Option<[f32; 2]>> {
        self.positions.get(&canvas).cloned().unwrap_or_default()
    }

    /// The host element whose mounted descendant is under this pointer.
    pub(super) fn hovered_host(&self, canvas: Entity, pointer: usize) -> Option<u32> {
        self.hosts
            .values()
            .filter_map(|hosts| hosts.get(pointer))
            .flatten()
            .find(|host| host.canvas == canvas)
            .map(|host| host.node)
    }

    /// The hosts the pointer at `pointer` on the mounted canvas `canvas` is
    /// seen through, innermost first.
    pub(super) fn hosts(&self, canvas: Entity, pointer: usize) -> &[Reach] {
        self.hosts
            .get(&canvas)
            .and_then(|hosts| hosts.get(pointer))
            .map_or(&[], Vec::as_slice)
    }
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
    store: &'a UiDocumentStore,
    captures: &'a UiPointerCapture,
    window: WindowId,
    pointers: &'a PointerFrames,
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
    fn hosts(
        &self,
        positions: &HashMap<Entity, Vec<Option<[f32; 2]>>>,
    ) -> HashMap<Entity, Vec<Vec<Reach>>> {
        let mut hosts: HashMap<Entity, Vec<Vec<Reach>>> = HashMap::new();
        let count = self.pointers.all().len();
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
                    let (Some(position), Some(at_host)) = (at(current), at(mount.target.host))
                    else {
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
        state: &MountedUiInstance,
    ) -> Vec<Option<[f32; 2]>> {
        let count = self.pointers.all().len();
        let mut mine = vec![None; count];
        let mut reaches = vec![false; count];
        let Some(mount) = state.mount else {
            return mine;
        };
        let host = mount.target.host;
        let root = self.roots.get(&host).copied().unwrap_or(host);
        self.roots.insert(entity, root);
        let from_host = mount.placement.and_then(|placement| {
            Some((
                placement,
                placement.to_host.inverse()?,
                self.store.get(host)?,
            ))
        });
        if let Some((placement, from_host, host_state)) = from_host {
            let at_host = positions.get(&host).cloned().unwrap_or_default();
            let host_reached = self.reached.get(&host).cloned().unwrap_or_default();
            let tops = self.tops.entry(root).or_insert_with(|| vec![None; count]);
            for (index, frame) in self.pointers.all().iter().enumerate() {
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
                let rank = if holds(self.captures, self.window, frame, entity, state) {
                    Rank::Held
                } else if self
                    .captures
                    .is_bound_elsewhere(self.window, frame.pointer, entity)
                    || holds(self.captures, self.window, frame, host, host_state)
                {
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
/// something `node` holds, clear of boxes, scrollbars and popups drawn over it.
fn shows(host: &MountedUiInstance, at: [f32; 2], node: u32) -> bool {
    if super::scrolling::bar_at(host, at).is_some() {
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
