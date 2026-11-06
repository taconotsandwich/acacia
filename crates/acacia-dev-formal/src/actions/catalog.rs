use super::ActionSpec;

#[path = "catalog/first.rs"]
mod first;
#[path = "catalog/second.rs"]
mod second;

pub(super) const GROUPS: &[&[ActionSpec]] = &[first::ACTIONS, second::ACTIONS];
