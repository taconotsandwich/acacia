//! The boxes a document's `@container` rules ask about, and the settling of a
//! layout that those rules can change.

use std::collections::BTreeMap;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{ContainerBox, MediaEnvironment, QueryContainers, container_flip_readers};

use crate::components::UILayoutState;
use crate::ecs_dom::{UITreeView, UIWorldViews, collect_pre_order};
use crate::mounted::MountedUIInstance;

/// The query containers of a mounted canvas, as its last layout measured them.
pub(crate) struct Containers<'a, 'w> {
    view: UITreeView<'a, 'w>,
    /// Boxes to answer with in place of the ones the nodes hold, for asking
    /// what a layout that has not been committed yet would have answered.
    measured: Option<&'a BTreeMap<Entity, ContainerBox>>,
}

impl<'a, 'w> Containers<'a, 'w> {
    /// The containers as the canvas holds them.
    pub fn stored(view: UITreeView<'a, 'w>) -> Self {
        Self { view, measured: None }
    }

    /// The containers a just-finished layout pass measured, before they are
    /// written back to the nodes.
    pub fn measured(view: UITreeView<'a, 'w>, measured: &'a BTreeMap<Entity, ContainerBox>) -> Self {
        Self {
            view,
            measured: Some(measured),
        }
    }

    /// The box `node` answers with, or nothing when it is not a container.
    fn box_of(&self, node: Entity) -> Option<ContainerBox> {
        match self.measured {
            Some(measured) => measured.get(&node).copied(),
            None => self.view.container(node),
        }
    }

    /// Walk ancestors starting at `current` to find the nearest matching query container.
    pub(crate) fn query_ancestor(&self, mut current: Option<Entity>, name: Option<&str>) -> Option<ContainerBox> {
        while let Some(node) = current {
            if !self.view.is_live(node) {
                break;
            }
            if let Some(container) = self.box_of(node) {
                let named = self.view.style(node).container_name.as_deref();
                if name.is_none() || named == name {
                    return Some(container);
                }
            }
            current = self.view.parent(node);
        }
        None
    }
}

impl QueryContainers for Containers<'_, '_> {
    fn query_container(&self, element: Entity, name: Option<&str>) -> Option<ContainerBox> {
        let parent = self.view.parent(element);
        self.query_ancestor(parent, name)
    }
}

/// The box every query container of `state` was just laid out as.
fn measure(world: &World, state: &MountedUIInstance) -> BTreeMap<Entity, ContainerBox> {
    let mut boxes = BTreeMap::new();
    let views = UIWorldViews::new(world);
    let tree = views.tree(state);
    for entity in tree.pre_order() {
        let kind = tree.style(entity).container_type;
        if !kind.is_container() {
            continue;
        }
        let Some(taffy) = tree.taffy_node(entity) else {
            continue;
        };
        let (width, height) = state.layout_tree.content_box(taffy);
        boxes.insert(entity, ContainerBox { width, height, kind });
    }
    boxes
}

/// Take in what the layout pass that just ran measured, and say whether the
/// document has to be laid out again.
pub fn settle(
    world: &mut World,
    state: &mut MountedUIInstance,
    media: MediaEnvironment,
    _time_secs: f64,
    history: &mut Vec<BTreeMap<Entity, ContainerBox>>,
) -> bool {
    settle_with_motion(world, state, media, history, None)
}

pub(crate) fn settle_with_motion(
    world: &mut World,
    state: &mut MountedUIInstance,
    media: MediaEnvironment,
    history: &mut Vec<BTreeMap<Entity, ContainerBox>>,
    motion: Option<&mut crate::systems::style::CanvasMotionBatch>,
) -> bool {
    let skip = {
        let views = UIWorldViews::new(world);
        let tree = views.tree(state);
        let none_now = tree
            .pre_order()
            .all(|node| !tree.style(node).container_type.is_container());
        let none_before = tree.pre_order().all(|node| tree.container(node).is_none());
        none_now && none_before
    };
    if skip {
        return false;
    }
    let boxes = measure(world, state);

    let readers = {
        let views = UIWorldViews::new(world);
        let tree = views.tree(state);
        container_flip_readers(
            &tree,
            tree.pre_order(),
            &state.stylesheets,
            media,
            &Containers::stored(tree),
            &Containers::measured(tree, &boxes),
        )
    };
    for entity in collect_pre_order(world, state.root()) {
        if let Some(mut layout) = world.get_component_mut::<UILayoutState>(entity) {
            layout.container = boxes.get(&entity).copied();
        }
    }
    if readers.is_empty() {
        return false;
    }

    if history.contains(&boxes) {
        tracing::warn!(
            target: "acacia_ui::layout",
            elements = readers.len(),
            passes = history.len(),
            "container queries do not settle: a rule they select changes the box they read"
        );
        return false;
    }
    history.push(boxes);

    for node in readers {
        state.mark_dirty_slot(world, node, DirtyFlags::STYLE_DIRTY);
    }
    crate::systems::style::resolve_styles_with_motion(world, state, media, motion, false);
    state.any_dirty(world, DirtyFlags::LAYOUT_DIRTY)
}
