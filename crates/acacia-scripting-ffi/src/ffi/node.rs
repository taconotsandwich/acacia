use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;

fn require_non_blank<'a>(value: &'a str, field: &str) -> Result<&'a str, StatusCode> {
    if value.trim().is_empty() {
        set_last_error(&format!("{field} cannot be empty"));
        return Err(StatusCode::InvalidArgument);
    }
    Ok(value)
}

fn parse_node_id(bytes: &[u8; 16]) -> Result<uuid::Uuid, StatusCode> {
    let node_id = uuid::Uuid::from_bytes(*bytes);
    if node_id.is_nil() {
        set_last_error("node id cannot be empty");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(node_id)
}

mod clone;
mod identity;
mod lifecycle;
mod load;
mod query;
mod tags;

pub use clone::acacia_node_clone;
pub use identity::{
    acacia_node_create_with_dimension, acacia_node_get_dimension, acacia_node_get_id, acacia_node_get_loaded_root_id,
    acacia_node_get_role, acacia_node_is_loaded_root, acacia_node_is_node,
};
pub use lifecycle::{acacia_node_destroy, acacia_node_destroy_batch, acacia_node_destroy_deferred};
pub use load::{
    acacia_node_get_loaded_count, acacia_node_get_loaded_ids, acacia_node_load, acacia_node_load_allow_activation,
    acacia_node_load_async, acacia_node_load_cancel, acacia_node_load_dispose, acacia_node_load_get_node_id,
    acacia_node_load_get_root, acacia_node_load_is_complete, acacia_node_load_is_ready, acacia_node_load_progress,
    acacia_node_unload,
};
pub use query::{acacia_node_find_by_id, acacia_node_find_by_name, acacia_node_get_root_count, acacia_node_get_roots};
pub use tags::{
    acacia_node_find_tags, acacia_node_find_tags_batch, acacia_node_tags_change, acacia_node_tags_get,
    acacia_node_tags_match,
};

#[cfg(test)]
#[path = "../tests/ffi/node/mod.rs"]
mod tests;
