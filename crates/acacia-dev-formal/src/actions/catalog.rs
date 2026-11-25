use super::ActionSpec;

#[path = "catalog/first.rs"]
mod first;
#[path = "catalog/second.rs"]
mod second;
#[path = "catalog/tween.rs"]
mod tween;

pub(super) const GROUPS: &[&[ActionSpec]] = &[first::ACTIONS, second::ACTIONS, tween::ACTIONS];
