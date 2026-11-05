use acacia_behavior::{BehaviorGraph, GraphError, VmError};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;

pub(super) unsafe fn bytes_from_raw<'a>(
    pointer: *const u8,
    length: i32,
    label: &str,
) -> Result<&'a [u8], StatusCode> {
    if length < 0 {
        set_last_error(&format!("{label} length must be non-negative"));
        return Err(StatusCode::InvalidArgument);
    }
    if pointer.is_null() {
        set_last_error(&format!("{label} pointer is null"));
        return Err(StatusCode::InvalidArgument);
    }
    Ok(unsafe { std::slice::from_raw_parts(pointer, length as usize) })
}

pub(super) unsafe fn utf8_from_raw<'a>(
    pointer: *const u8,
    length: i32,
    label: &str,
) -> Result<&'a str, StatusCode> {
    let bytes = unsafe { bytes_from_raw(pointer, length, label)? };
    std::str::from_utf8(bytes).map_err(|_| {
        set_last_error(&format!("{label} is not valid UTF-8"));
        StatusCode::InvalidArgument
    })
}

pub(super) unsafe fn graph_from_raw(
    pointer: *const u8,
    length: i32,
) -> Result<BehaviorGraph, StatusCode> {
    let bytes = unsafe { bytes_from_raw(pointer, length, "behavior graph")? };
    BehaviorGraph::from_runtime_bytes(bytes).map_err(map_graph_error)
}

fn map_graph_error(error: GraphError) -> StatusCode {
    set_last_error(&format!("invalid behavior graph: {error}"));
    StatusCode::InvalidArgument
}

pub(super) fn map_vm_error(error: VmError) -> StatusCode {
    let status = if matches!(&error, VmError::RuntimeInvariant(_)) {
        StatusCode::InternalError
    } else {
        StatusCode::InvalidArgument
    };
    set_last_error(&format!("behavior operation failed: {error}"));
    status
}
