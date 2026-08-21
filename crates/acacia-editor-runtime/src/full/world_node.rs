mod canonicalize;
mod live_apply;
mod script_application;

pub(super) use canonicalize::{canonicalize_file, expand_project_instances};
pub(super) use live_apply::apply_to_live_world;

#[cfg(test)]
#[path = "../tests/full/world_node/mod.rs"]
mod tests;
