use std::collections::{BTreeSet, HashMap, HashSet};

use acacia_core::{Entity, Rect};
use acacia_ecs::World;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::Transform;

use crate::components::UIElement;
use crate::ecs_dom::{UITreeView, UIWorldViews, collect_pre_order, ui_parent};
use crate::mounted::MountedUIInstance;
use crate::systems::coordinates::{ChildSpace, placed_coordinates};

#[derive(Default)]
pub(crate) struct PlacementState {
    entries: HashMap<Entity, Placement>,
    dirty: HashSet<Entity>,
    revision: u64,
    box_moves: u64,
}

impl PlacementState {
    /// How often the box of an element or of a run of text came out
    /// different: elsewhere, of another size, or there or gone. Text counts
    /// because it sets how far the element around it scrolls. The count never
    /// goes back, whatever is laid out afresh.
    pub fn box_moves(&self) -> u64 {
        self.box_moves
    }

    /// Forget every placement, so each is worked out against a layout tree
    /// built afresh.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.dirty.clear();
    }

    pub fn invalidate(&mut self, node: Entity) {
        self.dirty.insert(node);
    }

    pub fn evict(&mut self, node: Entity) {
        self.dirty.remove(&node);
        self.entries.remove(&node);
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
    parent_space: (Option<Entity>, u64),
    drawing: DrawingInputs,
    child_origin: [u32; 2],
    child_revision: u64,
}

fn rect_key(rect: Rect) -> [u32; 4] {
    [rect.x, rect.y, rect.width, rect.height].map(f32::to_bits)
}

pub fn begin(world: &World, state: &mut MountedUIInstance) {
    let nodes = collect_pre_order(world, state.root());
    let views = UIWorldViews::new(world);
    let view = views.tree_parts(
        state.root(),
        &state.visual_order,
        &state.popups,
        &state.font_metrics,
        state.device_ratio,
    );
    for entity in nodes {
        if view.dirty(entity).contains(DirtyFlags::LAYOUT_DIRTY) {
            state.placements.invalidate(entity);
        }
    }
}

fn depth(world: &World, root: Entity, mut node: Entity) -> usize {
    let mut depth = 0;
    while let Some(parent) = ui_parent(world, root, node) {
        depth += 1;
        node = parent;
    }
    depth
}

/// Settle placement dependencies against current geometry.
pub fn settle(world: &mut World, state: &mut MountedUIInstance) {
    for node in state.layout_tree.take_layout_changes() {
        let entity = state.layout_tree.node_data(node).entity;
        if world.is_alive(entity) {
            state.placements.invalidate(entity);
        }
    }
    if state.placements.dirty.is_empty() {
        return;
    }
    let root = state.root();
    let mut dirty = std::mem::take(&mut state.placements.dirty);
    let mut pending: BTreeSet<(usize, Entity)> = dirty
        .drain()
        .filter(|&node| world.is_alive(node))
        .map(|node| (depth(world, root, node), node))
        .collect();
    state.placements.dirty = dirty;

    // Placing a node writes only to `state`, so one set of views serves the
    // whole pass and the moved nodes are marked in the world after it.
    let mut moved: Vec<Entity> = Vec::new();
    let views = UIWorldViews::new(world);
    while let Some((node_depth, node)) = pending.pop_first() {
        if !world.is_alive(node) {
            continue;
        }
        #[cfg(any(test, feature = "test-support"))]
        crate::test_support::record(crate::test_support::Work::Placement(node));
        let old = state.placements.entries.remove(&node);
        let parent = ui_parent(world, root, node);
        let space = if node == root {
            Some((ChildSpace::root(), 0))
        } else {
            parent
                .and_then(|parent| state.placements.entries.get(&parent))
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
        let (new, child_links, hoisted_children, clips) = {
            let view = views.tree(state);
            let new = space.and_then(|(space, parent_revision)| {
                if view.style(node).display == acacia_ui_style::Display::Contents {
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
                let taffy_node = view.taffy_node(node);
                let local = state
                    .inline_layout
                    .node_box(node)
                    .or_else(|| taffy_node.map(|id| state.layout_tree.layout(id)))?;
                let coordinates =
                    placed_coordinates(view, &state.layout_tree, &state.inline_layout, node, local, space);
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
            let ov = view.style(node).overflow();
            let clips = ov.x.clips() || ov.y.clips();
            let hoisted: Vec<Entity> = view
                .taffy_node(node)
                .map(|taffy_id| {
                    state
                        .layout_tree
                        .hoisted_children(taffy_id)
                        .iter()
                        .map(|&hoisted| state.layout_tree.node_data(hoisted).entity)
                        .collect()
                })
                .unwrap_or_default();
            (new, view.children(node).to_vec(), hoisted, clips)
        };

        if old.as_ref().zip(new.as_ref()).is_some_and(|(old, new)| {
            old.local == new.local
                && old.parent_space == new.parent_space
                && old.drawing == new.drawing
                && old.child_origin == new.child_origin
        }) {
            if let Some(old) = old {
                state.placements.entries.insert(node, old);
            }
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
            state.placements.box_moves = state
                .placements
                .box_moves
                .checked_add(1)
                .expect("box move count exhausted");
            state.geometry_cache.remove(node);
            moved.push(node);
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
        if let Some(new) = new {
            state.placements.entries.insert(node, new);
        }
        if changed_space {
            pending.extend(child_links.into_iter().map(|child| (node_depth + 1, child)));
            for hoisted in hoisted_children {
                pending.insert((depth(world, root, hoisted), hoisted));
            }
            if clips {
                enqueue_sticky_descendants(world, root, views.tree(state), node, &mut pending);
            }
        }
    }
    drop(views);
    for node in moved {
        state.mark_local(world, node, DirtyFlags::PAINT_DIRTY);
        if world.get::<UIElement>(node).is_some_and(|el| el.tag == "svg") {
            state.mark_svg_descendants_paint_dirty(world, node);
        }
    }
}

fn enqueue_sticky_descendants(
    world: &World,
    root: Entity,
    view: UITreeView<'_, '_>,
    scroller: Entity,
    pending: &mut BTreeSet<(usize, Entity)>,
) {
    let mut stack = view.children(scroller).to_vec();
    while let Some(desc) = stack.pop() {
        let style = view.style(desc);
        if style.position == acacia_ui_style::Position::Fixed {
            continue;
        }
        if style.position == acacia_ui_style::Position::Sticky {
            pending.insert((depth(world, root, desc), desc));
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
            stack.extend_from_slice(view.children(desc));
        }
    }
}
