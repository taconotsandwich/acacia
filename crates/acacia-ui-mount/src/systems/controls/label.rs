use std::collections::HashMap;

use acacia_core::Entity;

use crate::ecs_dom::UITreeView;

use super::{control_kind, is_within_disabled_control, panels, split};

/// Whether `idx` is an HTML labelable element: an `<input>` of every type
/// but `hidden` among them (HTML §4.10.2).
pub(crate) fn is_labelable(view: UITreeView<'_, '_>, idx: Entity) -> bool {
    match view.tag(idx) {
        "button" | "progress" | "select" | "textarea" => true,
        "input" => control_kind(view, idx).is_some(),
        _ => false,
    }
}

/// The labelable control associated with a `<label>` element (`for="id"`, or
/// the first labelable descendant when `for` is absent).
pub fn labeled_control(view: UITreeView<'_, '_>, label: Entity) -> Option<Entity> {
    resolve_labeled_control(view, label, |id| view.pre_order().find(|&idx| view.id(idx) == Some(id)))
}

/// [`labeled_control`], with `first_with_id` finding the first element in
/// document order that has an id.
fn resolve_labeled_control(
    view: UITreeView<'_, '_>,
    label: Entity,
    first_with_id: impl FnOnce(&str) -> Option<Entity>,
) -> Option<Entity> {
    if view.tag(label) != "label" {
        return None;
    }
    if let Some(target_id) = view.value(label, "for") {
        if target_id.is_empty() {
            return None;
        }
        let target = first_with_id(target_id)?;
        return is_labelable(view, target).then_some(target);
    }
    first_labelable_descendant(view, label)
}

fn first_labelable_descendant(view: UITreeView<'_, '_>, root: Entity) -> Option<Entity> {
    let mut stack: Vec<Entity> = view.children(root).iter().rev().copied().collect();
    while let Some(node) = stack.pop() {
        if is_labelable(view, node) {
            return Some(node);
        }
        stack.extend(view.children(node).iter().rev().copied());
    }
    None
}

/// The displayed `<label>` elements of every control in a document.
///
/// One walk finds them all, so a reader that names every control does not
/// walk the document for each.
pub(crate) struct ControlLabels(HashMap<Entity, Vec<Entity>>);

impl ControlLabels {
    pub(crate) fn new(view: UITreeView<'_, '_>) -> Self {
        let mut first_with_id = HashMap::new();
        let mut shown = Vec::new();
        for idx in view.pre_order() {
            if let Some(id) = view.id(idx) {
                first_with_id.entry(id).or_insert(idx);
            }
            if view.tag(idx) == "label"
                && view.is_displayed(idx)
                && panels::shown(view, idx)
                && split::shown(view, idx)
                && !is_aria_hidden(view, idx)
            {
                shown.push(idx);
            }
        }
        let mut labels = HashMap::<Entity, Vec<Entity>>::new();
        for label in shown {
            if let Some(control) = resolve_labeled_control(view, label, |id| first_with_id.get(id).copied()) {
                labels.entry(control).or_default().push(label);
            }
        }
        Self(labels)
    }

    /// The labels of `control` in document order.
    pub(crate) fn of(&self, control: Entity) -> &[Entity] {
        self.0.get(&control).map_or(&[], Vec::as_slice)
    }
}

fn is_aria_hidden(view: UITreeView<'_, '_>, idx: Entity) -> bool {
    let mut current = Some(idx);
    while let Some(node) = current {
        if matches!(view.value(node, "aria-hidden"), Some(value) if value.trim().eq_ignore_ascii_case("true")) {
            return true;
        }
        current = view.parent(node);
    }
    false
}

/// Starting from a hit node, resolve the enabled, displayed control that a
/// surrounding `<label>` activates, unless the hit already landed inside a
/// nested control or `command` element.
pub fn activatable_target(view: UITreeView<'_, '_>, start: Entity) -> Option<Entity> {
    let mut current = Some(start);
    while let Some(idx) = current {
        if control_kind(view, idx).is_some() || super::has_command_attribute(view, idx) {
            return None;
        }
        if view.tag(idx) == "label" {
            let target = labeled_control(view, idx)?;
            return (!is_within_disabled_control(view, target)
                && view.is_displayed(target)
                && panels::shown(view, target)
                && split::shown(view, target))
            .then_some(target);
        }
        current = view.parent(idx);
    }
    None
}
