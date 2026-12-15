use acacia_core::Rect;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::Transform;
use std::collections::{BTreeSet, HashSet};

use crate::mounted::MountedUIInstance;
use crate::systems::coordinates::{ChildSpace, placed_coordinates};

#[derive(Default)]
pub(crate) struct PlacementState {
    entries: Vec<Option<Placement>>,
    dirty: HashSet<u32>,
    revision: u64,
}

impl PlacementState {
    pub(crate) fn for_nodes(node_count: usize) -> Self {
        let mut state = Self::default();
        state.reserve(node_count);
        state
    }

    /// Marking holds at most one entry per node, and a prepared style write marks
    /// nodes without allocating, so a mount sets this room aside up front.
    pub fn reserve(&mut self, node_count: usize) {
        self.dirty.reserve(node_count.saturating_sub(self.dirty.len()));
    }

    pub fn invalidate(&mut self, node: u32) {
        self.dirty.insert(node);
    }

    pub fn evict(&mut self, node: u32) {
        self.dirty.remove(&node);
        if let Some(entry) = self.entries.get_mut(node as usize) {
            *entry = None;
        }
    }
}

#[derive(PartialEq)]
struct DrawingInputs {
    border: [u32; 4],
    content: Option<[u32; 4]>,
    fragments: Vec<[u32; 4]>,
}

struct Placement {
    local: [u32; 4],
    parent_space: (Option<u32>, u64),
    drawing: DrawingInputs,
    child_origin: [u32; 2],
    child_revision: u64,
}

fn rect_key(rect: Rect) -> [u32; 4] {
    [rect.x, rect.y, rect.width, rect.height].map(f32::to_bits)
}

pub fn begin(state: &mut MountedUIInstance) {
    let mut cursor = 0u32;
    while let Some(index) = state.next_live_index(cursor) {
        cursor = index + 1;
        if state
            .view()
            .live_node(index)
            .is_some_and(|node| node.state().dirty.contains(DirtyFlags::LAYOUT_DIRTY))
        {
            state.placements.invalidate(index);
        }
    }
}

fn depth(state: &MountedUIInstance, mut node: u32) -> usize {
    let mut depth = 0;
    while let Some(parent) = state.view().parent(node) {
        depth += 1;
        node = parent;
    }
    depth
}

/// Settle placement dependencies against current geometry. The frame's final
/// call follows fixed-point layout; unchanged child spaces end propagation.
pub fn settle(state: &mut MountedUIInstance) {
    for node in state.layout_tree.take_layout_changes() {
        let dom_index = state.layout_tree.node_data(node).dom_index;
        if state.is_live(dom_index) {
            state.placements.invalidate(dom_index);
        }
    }
    if state.placements.dirty.is_empty() {
        return;
    }
    state.placements.entries.resize_with(state.node_count(), || None);
    let mut dirty = std::mem::take(&mut state.placements.dirty);
    let mut pending: BTreeSet<_> = dirty
        .drain()
        .filter(|&node| state.is_live(node))
        .map(|node| (depth(state, node), node))
        .collect();
    // Back with its capacity, so the writes before the next layout don't allocate.
    state.placements.dirty = dirty;
    while let Some((depth, node)) = pending.pop_first() {
        if !state.is_live(node) {
            continue;
        }
        #[cfg(any(test, feature = "test-support"))]
        crate::test_support::record(crate::test_support::Work::Placement(node));
        let old = state.placements.entries[node as usize].take();
        let parent = state.view().parent(node);
        let space = if node == state.root() {
            Some((ChildSpace::root(), 0))
        } else {
            parent
                .and_then(|parent| state.placements.entries[parent as usize].as_ref())
                .map(|parent| {
                    (
                        ChildSpace {
                            origin: parent.child_origin.map(f32::from_bits),
                            transform: Transform::IDENTITY,
                            perspective: Transform::IDENTITY,
                        },
                        parent.child_revision,
                    )
                })
        };
        let new = space.and_then(|(space, parent_revision)| {
            if state.style(node).display == acacia_ui_style::Display::Contents {
                let border = Rect {
                    x: space.origin[0],
                    y: space.origin[1],
                    width: 0.0,
                    height: 0.0,
                };
                return Some(Placement {
                    local: rect_key(Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 0.0,
                        height: 0.0,
                    }),
                    parent_space: (parent, parent_revision),
                    drawing: DrawingInputs {
                        border: rect_key(border),
                        content: None,
                        fragments: Vec::new(),
                    },
                    child_origin: space.origin.map(f32::to_bits),
                    child_revision: 0,
                });
            }
            let taffy_node = state.view().live_node(node).and_then(|n| n.state().taffy_node);
            let local = state
                .inline_layout
                .node_box(node)
                .or_else(|| taffy_node.map(|node| state.layout_tree.layout(node)))?;
            let coordinates = placed_coordinates(
                state.view(),
                &state.layout_tree,
                &state.inline_layout,
                node,
                local,
                space,
            );
            let content = taffy_node.map(|id| {
                let (x, y) = state.layout_tree.content_origin(id);
                let (width, height) = state.layout_tree.content_box(id);
                [x, y, width, height].map(f32::to_bits)
            });
            Some(Placement {
                local: rect_key(local),
                parent_space: (parent, parent_revision),
                drawing: DrawingInputs {
                    border: rect_key(coordinates.border_box),
                    content,
                    fragments: state
                        .inline_layout
                        .fragments(node)
                        .iter()
                        .copied()
                        .map(rect_key)
                        .collect(),
                },
                child_origin: coordinates.child_origin.map(f32::to_bits),
                child_revision: 0,
            })
        });
        if old.as_ref().zip(new.as_ref()).is_some_and(|(old, new)| {
            old.local == new.local
                && old.parent_space == new.parent_space
                && old.drawing == new.drawing
                && old.child_origin == new.child_origin
        }) {
            state.placements.entries[node as usize] = old;
            continue;
        }
        let child_space = |placement: &Placement| {
            (
                placement.child_origin,
                placement.drawing.content.map(|content| [content[0], content[1]]),
            )
        };
        let changed_space = old.as_ref().map(child_space) != new.as_ref().map(child_space);
        if old.as_ref().map(|old| &old.drawing) != new.as_ref().map(|new| &new.drawing) {
            state.geometry_cache.remove(node);
            if let Some(mut live) = state.live_node_mut(node) {
                live.mark_local(DirtyFlags::PAINT_DIRTY);
            }
            if state.view().node(node).tag == "svg" {
                state.mark_svg_descendants_paint_dirty(node);
            }
        }
        let mut new = new;
        if let Some(new) = &mut new {
            new.child_revision = if changed_space {
                state.placements.revision = state
                    .placements
                    .revision
                    .checked_add(1)
                    .expect("placement revision exhausted");
                state.placements.revision
            } else {
                old.as_ref().unwrap().child_revision
            };
        }
        state.placements.entries[node as usize] = new;
        if changed_space {
            pending.extend(state.view().children(node).iter().map(|&child| (depth + 1, child)));
            if let Some(taffy_id) = state.view().live_node(node).and_then(|n| n.state().taffy_node) {
                for &hoisted in state.layout_tree.hoisted_children(taffy_id) {
                    let dom_idx = state.layout_tree.node_data(hoisted).dom_index;
                    pending.insert((depth_of(state, dom_idx), dom_idx));
                }
            }
            let ov = state.style(node).overflow();
            if ov.x.clips() || ov.y.clips() {
                enqueue_sticky_descendants(state, node, &mut pending);
            }
        }
    }
}

fn depth_of(state: &MountedUIInstance, node: u32) -> usize {
    depth(state, node)
}

fn enqueue_sticky_descendants(state: &MountedUIInstance, scroller: u32, pending: &mut BTreeSet<(usize, u32)>) {
    let mut stack = state.view().children(scroller).to_vec();
    while let Some(desc) = stack.pop() {
        let style = state.style(desc);
        if style.position == acacia_ui_style::Position::Fixed {
            continue;
        }
        if style.position == acacia_ui_style::Position::Sticky {
            pending.insert((depth(state, desc), desc));
        }
        let ov = style.overflow();
        let clips = matches!(
            ov.x,
            acacia_ui_style::Overflow::Hidden | acacia_ui_style::Overflow::Scroll | acacia_ui_style::Overflow::Auto
        ) || matches!(
            ov.y,
            acacia_ui_style::Overflow::Hidden | acacia_ui_style::Overflow::Scroll | acacia_ui_style::Overflow::Auto
        );
        if !clips {
            stack.extend_from_slice(state.view().children(desc));
        }
    }
}
