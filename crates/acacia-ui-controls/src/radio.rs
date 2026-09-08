//! What a press does to a group of radios.
//!
//! A radio is not a toggle. It turns on and never off, and turning one on is
//! what turns the rest of its group off, so a group always answers with one
//! member or with none at all. The rule is stated once here, over the state the
//! members already hold, so the runtime and the editor reduce a group the same
//! way and neither keeps a group list of its own.

/// One member of a radio group, as the reducer sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RadioMember {
    /// Whether this member is the one currently on.
    pub checked: bool,
    /// Whether it refuses input, itself or through what contains it.
    pub disabled: bool,
}

/// What a press leaves a group holding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadioPress {
    /// Nothing changes: the member refuses the press, or is already the one on.
    Unchanged,
    /// The member at this position is now the only one on, and every other
    /// member of the group is off.
    Selected(usize),
}

/// The member a group holds, or `None` when it holds none.
///
/// An author who wrote `checked` on several members wrote one group with
/// several answers; the last of them is the one a reader is given, the way the
/// last of several equal declarations is the one a style keeps.
pub fn selected(members: &[RadioMember]) -> Option<usize> {
    members.iter().rposition(|member| member.checked)
}

/// What pressing the member at `pressed` does to the group.
///
/// A member that refuses input refuses the press, and one already on has
/// nowhere to go: a radio that is on stays on until another takes its place.
/// A position no member has is not a press on this group at all.
pub fn press(members: &[RadioMember], pressed: usize) -> RadioPress {
    match members.get(pressed) {
        Some(member) if !member.disabled && !member.checked => RadioPress::Selected(pressed),
        _ => RadioPress::Unchanged,
    }
}

#[cfg(test)]
#[path = "tests/radio/mod.rs"]
mod tests;
