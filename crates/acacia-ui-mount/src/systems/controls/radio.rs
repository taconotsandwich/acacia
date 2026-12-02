//! Which radios one press answers for.
//!
//! A radio belongs to the group its author wrote it into, and membership is
//! derived from that markup every time it is needed rather than stored: a
//! document that mounts, restyles or reloads can then never carry a group list
//! that disagrees with what was written. What a press does to the members once
//! they are known is the shared reducer's rule, not this module's.

use acacia_ui_controls::{RadioMember, RadioPress};

use crate::mounted::{MountedDom, MountedUiInstance};

use super::{ControlKind, control_kind, is_within_disabled_control};

/// The tag an author groups form controls with.
const FORM_TAG: &str = "form";

/// The nearest ancestor `<form>` `node` was written in, or `None` when it was
/// written outside any `<form>`.
fn form_owner(view: MountedDom<'_>, node: u32) -> Option<u32> {
    let mut current = view.parent(node);
    while let Some(idx) = current {
        if view.node(idx).tag == FORM_TAG {
            return Some(idx);
        }
        current = view.parent(idx);
    }
    None
}

/// Every radio in the same group as `radio`, in document order.
///
/// A group is the radios under the nearest ancestor `<form>` -- or under the
/// document root when there is no `<form>` -- that carry the same non-empty
/// `name`. Nameless radios do not group.
pub fn members(view: MountedDom<'_>, radio: u32) -> Vec<u32> {
    let Some(name) = view.value(radio, "name").filter(|name| !name.is_empty()) else {
        return vec![radio];
    };
    let scope = form_owner(view, radio).unwrap_or_else(|| view.root());
    let mut found = Vec::new();
    collect(view, scope, name, &mut found);
    found
}

fn collect(view: MountedDom<'_>, node: u32, name: &str, out: &mut Vec<u32>) {
    for &child in view.children(node) {
        if view.node(child).tag == FORM_TAG {
            continue;
        }
        if control_kind(view, child) == Some(ControlKind::Radio) {
            if view.value(child, "name") == Some(name) {
                out.push(child);
            }
            continue;
        }
        collect(view, child, name, out);
    }
}

pub fn initialize(state: &mut MountedUiInstance) {
    let mut visited = vec![false; state.view().len()];
    for radio in 0..state.view().len() as u32 {
        if visited[radio as usize] || control_kind(state.view(), radio) != Some(ControlKind::Radio) {
            continue;
        }
        let group = members(state.view(), radio);
        let held: Vec<RadioMember> = group
            .iter()
            .map(|&node| RadioMember {
                checked: state.is_checked(node),
                disabled: state.is_disabled(node),
            })
            .collect();
        if let Some(selected) = acacia_ui_controls::radio::selected(&held) {
            super::set_checked(state, group[selected], true);
        }
        for node in group {
            visited[node as usize] = true;
        }
    }
}

/// Select `radio` in its group, reporting the element the change is addressed
/// to and the value the group now holds, or `None` when the press changes
/// nothing.
///
/// The whole group is reduced at once -- the pressed radio is on and every
/// other member is off -- so what a press produces is one change to a group and
/// not one change per member. It is addressed to the `<radio-group>` the author
/// wrote, because that is the element whose value this is; a group written
/// without one has no such element and answers as the radio that is now on.
pub fn select(state: &mut MountedUiInstance, radio: u32) -> Option<(u32, String)> {
    let view = state.view();
    let members = members(view, radio);
    let pressed = members.iter().position(|&member| member == radio)?;
    let held: Vec<RadioMember> = members
        .iter()
        .map(|&member| RadioMember {
            checked: view.is_checked(member),
            disabled: is_within_disabled_control(view, member),
        })
        .collect();
    let RadioPress::Selected(index) = acacia_ui_controls::radio::press(&held, pressed) else {
        return None;
    };
    let chosen = members[index];
    let value = view.value(chosen, "value").unwrap_or("on").to_owned();
    super::set_checked(state, chosen, true);
    Some((chosen, value))
}
