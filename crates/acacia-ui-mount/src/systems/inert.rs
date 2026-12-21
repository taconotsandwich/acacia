//! Inert subtrees (HTML §6.3).

use acacia_core::Entity;

use crate::ecs_dom::UITreeView;

const INERT: &str = "inert";

pub(crate) fn written_inert(view: UITreeView<'_, '_>, node: Entity) -> bool {
    view.value(node, INERT).is_some_and(|value| value.trim() != "false")
}

pub fn is_inert(view: UITreeView<'_, '_>, node: Entity) -> bool {
    std::iter::successors(Some(node), |&node| view.parent(node)).any(|node| written_inert(view, node))
}
