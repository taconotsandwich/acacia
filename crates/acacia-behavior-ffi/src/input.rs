use acacia_behavior::{BehaviorGraph, GraphError, VmError};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;

pub(super) fn parse_graph(bytes: &[u8]) -> Result<BehaviorGraph, StatusCode> {
    acacia_behavior::engine::behavior_graph_from_runtime_bytes(bytes).map_err(map_graph_error)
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
