use crate::RhiResult;

use super::super::common::invalid;

pub(super) fn require_index_buffer(
    operation: usize,
    command: Option<usize>,
    present: bool,
) -> RhiResult<()> {
    if present {
        Ok(())
    } else {
        Err(invalid(
            operation,
            command,
            "indexed draw has no index buffer",
        ))
    }
}
