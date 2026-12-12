use crate::mounted::MountedDom;

use super::{control_kind, is_within_disabled_control, panels, split};

/// Whether `idx` is an HTML labelable element: an `<input>` of every type
/// but `hidden` among them (HTML §4.10.2).
pub(crate) fn is_labelable(view: MountedDom<'_>, idx: u32) -> bool {
    match view.node(idx).tag.as_str() {
        "button" | "progress" | "select" | "textarea" => true,
        "input" => control_kind(view, idx).is_some(),
        _ => false,
    }
}

/// The labelable control associated with a `<label>` element (`for="id"`, or
/// the first labelable descendant when `for` is absent).
pub fn labeled_control(view: MountedDom<'_>, label: u32) -> Option<u32> {
    if view.node(label).tag != "label" {
        return None;
    }
    if let Some(target_id) = view.value(label, "for") {
        if target_id.is_empty() {
            return None;
        }
        let target = view
            .live_nodes()
            .find(|live| live.node().id.as_deref() == Some(target_id))?
            .index();
        return is_labelable(view, target).then_some(target);
    }
    first_labelable_descendant(view, label)
}

fn first_labelable_descendant(view: MountedDom<'_>, root: u32) -> Option<u32> {
    let mut stack: Vec<u32> = view.children(root).iter().rev().copied().collect();
    while let Some(node) = stack.pop() {
        if is_labelable(view, node) {
            return Some(node);
        }
        stack.extend(view.children(node).iter().rev().copied());
    }
    None
}

/// Every displayed `<label>` in document order associated with `control`.
pub fn labels_for_control(view: MountedDom<'_>, control: u32) -> Vec<u32> {
    if !is_labelable(view, control) {
        return Vec::new();
    }
    view.live_nodes()
        .filter_map(|live| {
            let idx = live.index();
            (live.node().tag == "label"
                && view.is_displayed(idx)
                && panels::shown(view, idx)
                && split::shown(view, idx)
                && !is_aria_hidden(view, idx)
                && labeled_control(view, idx) == Some(control))
            .then_some(idx)
        })
        .collect()
}

fn is_aria_hidden(view: MountedDom<'_>, idx: u32) -> bool {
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
pub fn activatable_target(view: MountedDom<'_>, start: u32) -> Option<u32> {
    let mut current = Some(start);
    while let Some(idx) = current {
        if control_kind(view, idx).is_some() || super::has_command_attribute(view, idx) {
            return None;
        }
        if view.node(idx).tag == "label" {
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
