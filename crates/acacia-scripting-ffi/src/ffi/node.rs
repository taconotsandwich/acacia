use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::StatusCode;

unsafe fn read_utf8(ptr: *const u8, len: i32, field: &str) -> Result<String, StatusCode> {
    if ptr.is_null() || len < 0 {
        set_last_error(&format!("invalid {field} pointer or length"));
        return Err(StatusCode::InvalidArgument);
    }

    let bytes = std::slice::from_raw_parts(ptr, len as usize);
    let value = std::str::from_utf8(bytes).map_err(|_| {
        set_last_error(&format!("{field} is not valid UTF-8"));
        StatusCode::InvalidArgument
    })?;
    Ok(value.to_string())
}

fn require_non_blank(value: String, field: &str) -> Result<String, StatusCode> {
    if value.trim().is_empty() {
        set_last_error(&format!("{field} cannot be empty"));
        return Err(StatusCode::InvalidArgument);
    }
    Ok(value)
}

mod clone;
mod groups;
mod identity;
mod lifecycle;
mod load;
mod query;

pub use clone::acacia_node_clone;
pub use groups::{
    acacia_node_find_by_group, acacia_node_find_by_group_batch, acacia_node_group_add,
    acacia_node_group_contains, acacia_node_group_remove,
};
pub use identity::{
    acacia_node_create_with_dimension, acacia_node_get_dimension, acacia_node_get_id,
    acacia_node_get_loaded_root_id, acacia_node_is_loaded_root, acacia_node_is_node,
};
pub use lifecycle::{acacia_node_destroy, acacia_node_destroy_batch, acacia_node_destroy_deferred};
pub use load::{
    acacia_node_get_loaded_count, acacia_node_get_loaded_ids, acacia_node_load,
    acacia_node_load_allow_activation, acacia_node_load_async, acacia_node_load_cancel,
    acacia_node_load_dispose, acacia_node_load_get_node_id, acacia_node_load_get_root,
    acacia_node_load_is_complete, acacia_node_load_is_ready, acacia_node_load_progress,
    acacia_node_unload,
};
pub use query::{
    acacia_node_find_by_id, acacia_node_find_by_name, acacia_node_find_by_tag,
    acacia_node_get_root_count, acacia_node_get_roots,
};

#[cfg(test)]
use groups::NodeGroups;

#[cfg(test)]
#[path = "../tests/ffi/node/mod.rs"]
mod tests;
