//! Which radios one press answers for.
//!
//! A radio belongs to the group its author wrote it into, and membership is
//! derived from that markup every time it is needed rather than stored: a
//! document that mounts, restyles or reloads can then never carry a group list
//! that disagrees with what was written. What a press does to the members once
//! they are known is the shared reducer's rule, not this module's.

use std::collections::HashSet;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_controls::{RadioMember, RadioPress};

use crate::ecs_dom::{UITreeView, UIWorldViews, collect_pre_order};
use crate::mounted::MountedUIInstance;

use super::{ControlKind, control_kind, is_within_disabled_control};

/// Every radio in the same group as `radio`, in document order.
///
/// A group is the radios that carry the same non-empty `name` and have the
/// same form owner, one `<form>` or none (HTML §4.10.5.1.18). Nameless radios
/// do not group.
pub fn members(view: UITreeView<'_, '_>, radio: Entity) -> Vec<Entity> {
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

pub fn initialize(world: &mut World, state: &mut MountedUIInstance) {
    let mut visited: HashSet<Entity> = HashSet::new();
    let mut nodes = collect_pre_order(world, state.root()).into_iter();
    loop {
        let (group, chosen) = {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            let Some(radio) =
                nodes.find(|node| !visited.contains(node) && control_kind(view, *node) == Some(ControlKind::Radio))
            else {
                break;
            };
            let group = members(view, radio);
            let held: Vec<RadioMember> = group
                .iter()
                .map(|&node| RadioMember {
                    checked: view.is_checked(node),
                    disabled: view.is_disabled(node),
                })
                .collect();
            let chosen = acacia_ui_controls::radio::selected(&held).map(|idx| group[idx]);
            (group, chosen)
        };
        if let Some(selected) = chosen {
            super::set_checked(world, state, selected, true);
        }
        for node in group {
            visited.insert(node);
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
pub fn select(world: &mut World, state: &mut MountedUIInstance, radio: Entity) -> Option<(Entity, String)> {
    let (chosen, value) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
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
        (chosen, value)
    };
    super::set_checked(world, state, chosen, true);
    Some((chosen, value))
}
