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
    if view.tag(label) != "label" {
        return None;
    }
    if let Some(target_id) = view.value(label, "for") {
        if target_id.is_empty() {
            return None;
        }
        let target = view.pre_order().find(|&idx| view.id(idx) == Some(target_id))?;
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

/// Every displayed `<label>` in document order associated with `control`.
pub fn labels_for_control(view: UITreeView<'_, '_>, control: Entity) -> Vec<Entity> {
    if !is_labelable(view, control) {
        return Vec::new();
    }
    view.pre_order()
        .filter(|&idx| {
            view.tag(idx) == "label"
                && view.is_displayed(idx)
                && panels::shown(view, idx)
                && split::shown(view, idx)
                && !is_aria_hidden(view, idx)
                && labeled_control(view, idx) == Some(control)
        })
        .collect()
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
