//! The boxes a document's `@container` rules ask about, and the settling of a
//! layout that those rules can change.
//!
//! A container query reads a box the same layout it feeds produced, so the two
//! are answered together: a pass lays the document out, the boxes it measured
//! say which rules flipped, restyling those elements is a new layout, and the
//! document has settled when a pass changes no answer. A document whose rules
//! contradict each other has no settled answer at all, which is said out loud
//! rather than hidden behind an iteration cap.

use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{ContainerBox, MediaEnvironment, QueryContainers, container_flip_readers};

use crate::dom::DomTree;
use crate::mounted::{MountedNode, MountedUiInstance};

/// The query containers of a mounted canvas, as its last layout measured them.
///
/// The name a box answers to is read from its computed style rather than from
/// the measurement, because naming a box moves nothing: a rename is a restyle
/// of what reads the box, not a remeasurement of the box itself.
pub(crate) struct Containers<'a> {
    dom: &'a DomTree,
    nodes: &'a [MountedNode],
    /// Boxes to answer with in place of the ones the nodes hold, for asking
    /// what a layout that has not been committed yet would have answered.
    measured: Option<&'a [Option<ContainerBox>]>,
}

impl<'a> Containers<'a> {
    /// The containers as the canvas holds them.
    pub fn stored(dom: &'a DomTree, nodes: &'a [MountedNode]) -> Self {
        Self {
            dom,
            nodes,
            measured: None,
        }
    }

    /// The containers a just-finished layout pass measured, before they are
    /// written back to the nodes.
    pub fn measured(dom: &'a DomTree, nodes: &'a [MountedNode], measured: &'a [Option<ContainerBox>]) -> Self {
        Self {
            dom,
            nodes,
            measured: Some(measured),
        }
    }

    /// The box `node` answers with, or nothing when it is not a container.
    fn box_of(&self, node: u32) -> Option<ContainerBox> {
        match self.measured {
            Some(measured) => measured.get(node as usize).copied().flatten(),
            None => self.nodes[node as usize].container,
        }
    }
    /// Walk ancestors starting at `current` to find the nearest matching query container.
    pub(crate) fn query_ancestor(&self, mut current: Option<u32>, name: Option<&str>) -> Option<ContainerBox> {
        while let Some(node) = current {
            if let Some(container) = self.box_of(node) {
                let named = self.nodes[node as usize].computed_style.container_name.as_deref();
                if name.is_none() || named == name {
                    return Some(container);
                }
            }
            current = self.dom.nodes[node as usize].parent;
        }
        None
    }
}

impl QueryContainers for Containers<'_> {
    fn query_container(&self, element: u32, name: Option<&str>) -> Option<ContainerBox> {
        // A box is never its own container: a query is asked of the box an
        // element is laid out inside, so the search starts at its parent.
        self.query_ancestor(self.dom.nodes[element as usize].parent, name)
    }
}

/// The box every query container of `state` was just laid out as.
///
/// The box is the space a child is sized against — the content box — because
/// that is what a query written under it is asking about: a padded box that
/// fits a 400px child is not a 400px container.
fn measure(state: &MountedUiInstance) -> Vec<Option<ContainerBox>> {
    (0..state.node_count())
        .map(|index| {
            let kind = state.nodes[index].computed_style.container_type;
            if !kind.is_container() {
                return None;
            }
            let taffy = state.nodes[index].taffy_node?;
            let (width, height) = state.layout_tree.content_box(taffy);
            Some(ContainerBox { width, height, kind })
        })
        .collect()
}

/// Take in what the layout pass that just ran measured, and say whether the
/// document has to be laid out again.
///
/// The measurement is what the queries now read, so it is compared with what
/// they read before: the elements whose rules answer differently are restyled,
/// and the answer is whether that restyle moved anything. `history` holds the
/// measurements of the earlier passes of this frame, which is how a document
/// that oscillates between two layouts is told apart from one still settling.
pub fn settle(
    state: &mut MountedUiInstance,
    media: MediaEnvironment,
    _time_secs: f64,
    history: &mut Vec<Vec<Option<ContainerBox>>>,
) -> bool {
    settle_with_motion(state, media, history, None)
}

pub(crate) fn settle_with_motion(
    state: &mut MountedUiInstance,
    media: MediaEnvironment,
    history: &mut Vec<Vec<Option<ContainerBox>>>,
    motion: Option<&mut crate::systems::style::CanvasMotionBatch>,
) -> bool {
    // A document with no query container in it before or after this pass has
    // no query to answer differently, whatever its rules ask, and measuring it
    // is what that costs: the common document pays one walk and no allocation.
    let none_now = state
        .nodes
        .iter()
        .all(|node| !node.computed_style.container_type.is_container());
    let none_before = state.nodes.iter().all(|node| node.container.is_none());
    if none_now && none_before {
        return false;
    }
    let boxes = measure(state);

    let readers = container_flip_readers(
        &state.view(),
        state.node_count() as u32,
        &state.stylesheets,
        media,
        &Containers::stored(state.dom(), &state.nodes),
        &Containers::measured(state.dom(), &state.nodes, &boxes),
    );
    for (node, container) in state.nodes.iter_mut().zip(boxes.iter()) {
        node.container = *container;
    }
    if readers.is_empty() {
        return false;
    }

    // A layout this frame already produced, that still wants a restyle, is one
    // the document is circling back to: the rules a query selects change the
    // box the query reads. There is no answer to settle on, so the last one
    // stands and the author is told which boxes were involved.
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

    // A flipped rule changes what the elements it matches inherit down, so
    // each is marked the way any other style change on that element is.
    for node in readers {
        state.mark_dirty(node, DirtyFlags::STYLE_DIRTY);
    }
    crate::systems::style::resolve_styles_with_motion(state, media, motion);
    state.any_dirty(DirtyFlags::LAYOUT_DIRTY)
}
