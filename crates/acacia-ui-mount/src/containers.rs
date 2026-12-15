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

use crate::mounted::{MountedDom, MountedUIInstance};

/// The query containers of a mounted canvas, as its last layout measured them.
///
/// The name a box answers to is read from its computed style rather than from
/// the measurement, because naming a box moves nothing: a rename is a restyle
/// of what reads the box, not a remeasurement of the box itself.
pub(crate) struct Containers<'a> {
    view: MountedDom<'a>,
    /// Boxes to answer with in place of the ones the nodes hold, for asking
    /// what a layout that has not been committed yet would have answered.
    measured: Option<&'a [Option<ContainerBox>]>,
}

impl<'a> Containers<'a> {
    /// The containers as the canvas holds them.
    pub fn stored(view: MountedDom<'a>) -> Self {
        Self { view, measured: None }
    }

    /// The containers a just-finished layout pass measured, before they are
    /// written back to the nodes.
    pub fn measured(view: MountedDom<'a>, measured: &'a [Option<ContainerBox>]) -> Self {
        Self {
            view,
            measured: Some(measured),
        }
    }

    /// The box `node` answers with, or nothing when it is not a container.
    fn box_of(&self, node: u32) -> Option<ContainerBox> {
        match self.measured {
            Some(measured) => measured.get(node as usize).copied().flatten(),
            None => self.view.live_node(node)?.state().container,
        }
    }
    /// Walk ancestors starting at `current` to find the nearest matching query container.
    pub(crate) fn query_ancestor(&self, mut current: Option<u32>, name: Option<&str>) -> Option<ContainerBox> {
        while let Some(node) = current {
            let Some(live) = self.view.live_node(node) else {
                break;
            };
            if let Some(container) = self.box_of(node) {
                let named = live.style().container_name.as_deref();
                if name.is_none() || named == name {
                    return Some(container);
                }
            }
            current = live.parent();
        }
        None
    }
}

impl QueryContainers for Containers<'_> {
    fn query_container(&self, element: u32, name: Option<&str>) -> Option<ContainerBox> {
        // A box is never its own container: a query is asked of the box an
        // element is laid out inside, so the search starts at its parent.
        let parent = self.view.live_node(element)?.parent();
        self.query_ancestor(parent, name)
    }
}

/// The box every query container of `state` was just laid out as.
///
/// The box is the space a child is sized against — the content box — because
/// that is what a query written under it is asking about: a padded box that
/// fits a 400px child is not a 400px container.
fn measure(state: &MountedUIInstance) -> Vec<Option<ContainerBox>> {
    let mut boxes = vec![None; state.node_count()];
    for live in state.live_nodes() {
        let kind = live.style().container_type;
        if !kind.is_container() {
            continue;
        }
        let Some(taffy) = live.state().taffy_node else {
            continue;
        };
        let (width, height) = state.layout_tree.content_box(taffy);
        boxes[live.index() as usize] = Some(ContainerBox { width, height, kind });
    }
    boxes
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
    state: &mut MountedUIInstance,
    media: MediaEnvironment,
    _time_secs: f64,
    history: &mut Vec<Vec<Option<ContainerBox>>>,
) -> bool {
    settle_with_motion(state, media, history, None)
}

pub(crate) fn settle_with_motion(
    state: &mut MountedUIInstance,
    media: MediaEnvironment,
    history: &mut Vec<Vec<Option<ContainerBox>>>,
    motion: Option<&mut crate::systems::style::CanvasMotionBatch>,
) -> bool {
    // A document with no query container in it before or after this pass has
    // no query to answer differently, whatever its rules ask, and measuring it
    // is what that costs: the common document pays one walk and no allocation.
    let none_now = state
        .live_nodes()
        .all(|node| !node.style().container_type.is_container());
    let none_before = state.live_nodes().all(|node| node.state().container.is_none());
    if none_now && none_before {
        return false;
    }
    let boxes = measure(state);

    let view = state.view();
    let readers = container_flip_readers(
        &view,
        view.live_nodes().map(|node| node.index()),
        &state.stylesheets,
        media,
        &Containers::stored(view),
        &Containers::measured(view, &boxes),
    );
    state.for_each_live_node_mut(|mut node| {
        let index = node.index() as usize;
        node.state_mut().container = boxes[index];
    });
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
        if let Some(mut live) = state.live_node_mut(node) {
            live.mark_dirty(DirtyFlags::STYLE_DIRTY);
        }
    }
    crate::systems::style::resolve_styles_with_motion(state, media, motion);
    state.any_dirty(DirtyFlags::LAYOUT_DIRTY)
}
