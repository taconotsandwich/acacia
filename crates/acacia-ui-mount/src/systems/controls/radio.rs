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

/// Every radio in the same group as `radio`, in document order.
///
/// A group is the radios that carry the same non-empty `name` and have the
/// same form owner, one `<form>` or none (HTML §4.10.5.1.18). Nameless radios
/// do not group.
pub fn members(view: MountedDom<'_>, radio: u32) -> Vec<u32> {
    let Some(name) = view.value(radio, "name").filter(|name| !name.is_empty()) else {
        return vec![radio];
    };
    let owner = super::form::owner(view, radio);
    super::form::tree_order(view)
        .filter(|&idx| {
            control_kind(view, idx) == Some(ControlKind::Radio)
                && view.value(idx, "name") == Some(name)
                && super::form::owner(view, idx) == owner
        })
        .collect()
}

pub fn initialize(state: &mut MountedUiInstance) {
    let mut visited = vec![false; state.node_count()];
    let mut cursor = 0u32;
    while let Some(radio) = state.next_live_index(cursor) {
        cursor = radio + 1;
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
/// other member is off -- so what a press produces is the newly selected
/// `<input type="radio">` in its `name` group (and only among radios of the
/// same form owner). Nameless radios act individually.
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
