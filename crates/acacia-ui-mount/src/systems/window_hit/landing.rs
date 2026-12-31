//! What a point on a canvas lands on, kept while the canvas stays as it was
//! read: a pointer that rests on a canvas nothing changes asks every frame.

use std::sync::PoisonError;

use acacia_core::Entity;
use acacia_ecs::World;

use super::super::hit_test::{CanvasPlans, top_box_at};
use super::super::scroll::bar::Scrollers;
use super::super::{focus, scroll};
use acacia_ui_api::UIDocumentInstanceId;
use acacia_ui_layout::DirtyFlags;

use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::mounted::MountedUIInstance;
use crate::systems::canvas_window_frame;

/// How many points of one canvas are kept: a few resting pointers. A pointer
/// that travels over a canvas that stays as it is leaves a point a step.
const KEPT: usize = 8;

/// What a point on a canvas lands on before a modal popup is asked what it
/// leaves in reach: the scrollbar there no popup covers, and the box hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Landing {
    pub(super) bar: Option<scroll::bar::BarHit>,
    pub(super) top: Option<Entity>,
}

/// What the kept plans of a canvas were made from: everything that says how
/// its boxes stack and which of them scroll, and nothing a mark that cannot
/// restack moves.
#[derive(Debug, PartialEq)]
struct PlannedFrom {
    instance: UIDocumentInstanceId,
    generation: u32,
    box_moves: u64,
    restacks: u64,
    frame: Option<([f32; 4], (f32, f32))>,
    popup_viewport: [f32; 4],
}

/// The landings read on a canvas since it last changed, by the point asked,
/// and how its boxes stack and which of them scroll, which every point not
/// asked before is read from.
#[derive(Debug, Default)]
pub(crate) struct Landings {
    /// The revision of the canvas the landings were read at: the semantics
    /// pass moves it after every mark.
    read_at: Option<u64>,
    planned_from: Option<PlannedFrom>,
    plans: Option<(CanvasPlans, Scrollers)>,
    at: Vec<([u32; 2], Landing)>,
}

impl Landings {
    /// Drop every landing, for a change no mark on an element says and no
    /// box stacks by.
    pub(crate) fn forget(&mut self) {
        self.at.clear();
    }

    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        self.at.len()
    }
}

#[cfg(test)]
thread_local! {
    /// How many landings this thread read from a canvas instead of keeping.
    pub(crate) static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What `position` on the canvas `state` lands on.
///
/// A landing is read from the boxes, styles and tree of the canvas. Every
/// change to one marks an element, and the mark stays until the semantics
/// pass moves the canvas's revision, so a landing is kept only while no
/// element carries a mark and the placement mark is the one it was read at.
/// An opacity the compositor carries moves without a mark and decides what
/// stacks over what, so nothing is kept while an element has one.
///
/// How the boxes stack and which of them scroll are kept longer: through a
/// mark that cannot restack, such as one for a colour or for what an element
/// means. Each write of something they are read from counts on the canvas
/// when it is made (a longhand the plan reads, a scroll offset, an element
/// that comes or goes, a layout mark set or taken) and the boxes a layout
/// pass moved are counted by it, so the plans are kept while both counts
/// stand, and a pointer that travels over a canvas whose colours change
/// walks it once for each.
pub(super) fn landing(world: &World, state: &MountedUIInstance, position: [f32; 2]) -> Landing {
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    let scroll_view = scroll::ScrollView {
        dom: view,
        layout_tree: &state.layout_tree,
        inline_layout: &state.inline_layout,
    };
    let anew = || (CanvasPlans::of(view, state), Scrollers::of(scroll_view, state.root()));
    if composited(view) {
        return read(state, scroll_view, &anew(), position);
    }
    let planned_from = PlannedFrom {
        instance: state.document_instance(),
        generation: state.generation(),
        box_moves: state.placements.box_moves(),
        restacks: state.marks.restacks(),
        frame: canvas_window_frame(world, state),
        popup_viewport: state.popup_viewport(),
    };
    let mut kept = state.landings.lock().unwrap_or_else(PoisonError::into_inner);
    let kept = &mut *kept;
    if kept.planned_from.as_ref() != Some(&planned_from)
        || kept.plans.as_ref().is_some_and(|(plans, _)| !plans.stand_for(state))
    {
        kept.plans = None;
        kept.at.clear();
        kept.planned_from = Some(planned_from);
    }
    let plans = kept.plans.get_or_insert_with(anew);
    if state.any_dirty(world, DirtyFlags::all()) {
        kept.at.clear();
        return read(state, scroll_view, plans, position);
    }
    let key = position.map(f32::to_bits);
    if kept.read_at != Some(state.presentation_revision) {
        kept.at.clear();
        kept.read_at = Some(state.presentation_revision);
    }
    if let Some((_, landing)) = kept.at.iter().find(|(at, _)| *at == key) {
        return *landing;
    }
    let landing = read(state, scroll_view, plans, position);
    if kept.at.len() >= KEPT {
        kept.at.clear();
    }
    kept.at.push((key, landing));
    landing
}

/// Whether an element of the canvas has an opacity the compositor carries.
fn composited(view: UITreeView<'_, '_>) -> bool {
    view.pre_order().any(|node| view.compositor_opacity(node).is_some())
}

fn read(
    state: &MountedUIInstance,
    view: scroll::ScrollView<'_, '_>,
    (plans, scrollers): &(CanvasPlans, Scrollers),
    position: [f32; 2],
) -> Landing {
    #[cfg(test)]
    READS.with(|reads| reads.set(reads.get() + 1));
    let top = top_box_at(view.dom, state, plans, position);
    let bar = scrollers
        .hit(view, position)
        .filter(|hit| !covered(view.dom, state, top, hit.node));
    Landing { bar, top }
}

/// Whether a popup that does not hold `node` is drawn over it where `top` is
/// the box hit.
fn covered(view: UITreeView<'_, '_>, state: &MountedUIInstance, top: Option<Entity>, node: Entity) -> bool {
    top.is_some_and(|top| {
        state
            .popups
            .iter()
            .any(|popup| focus::contains(view, popup.node, top) && !focus::contains(view, popup.node, node))
    })
}
