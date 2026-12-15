use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{CoreClrHost, callback::callback_error, managed_types};

/// Detached metadata for one managed action subscription, in event call order.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct InputHandlerInfo {
    pub user_index: u32,
    pub action_id: u64,
    pub event: String,
    pub owner: String,
    pub execution_order: i32,
    pub method: String,
    pub enabled: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum InputHandlerInspectionError {
    #[error("resolve input handler inspection: {0}")]
    Resolve(#[source] crate::hosting::runtime::ScriptingError),
    #[error("invalid input handler snapshot length {length}")]
    InvalidSnapshotLength { length: i32 },
    #[error("input handler snapshot length changed from {expected} to {actual}")]
    SnapshotLengthChanged { expected: i32, actual: i32 },
    #[error("invalid input handler snapshot: {0}")]
    InvalidSnapshot(#[source] serde_json::Error),
}

type ReadInputHandlers = unsafe extern "C" fn(*mut u8, i32) -> i32;
const MAX_RESPONSE_BYTES: i32 = 16 * 1024 * 1024;

impl CoreClrHost {
    pub fn input_handlers(&self, engine_dll: &Path) -> Result<Vec<InputHandlerInfo>, InputHandlerInspectionError> {
        let play_type = managed_types::PLAY_MODE_RUNTIME;
        // SAFETY: `PlayModeRuntime.ReadInputHandlers` is an
        // `UnmanagedCallersOnly` method taking a byte buffer and its capacity
        // and returning `int`.
        let read: ReadInputHandlers = unsafe {
            self.runtime
                .get_function_pointer(engine_dll, play_type, "ReadInputHandlers")
        }
        .map_err(callback_error(play_type, "ReadInputHandlers"))
        .map_err(InputHandlerInspectionError::Resolve)?;
        read_snapshot(read)
    }
}

fn read_snapshot(read: ReadInputHandlers) -> Result<Vec<InputHandlerInfo>, InputHandlerInspectionError> {
    // Both calls run synchronously on the play owner's thread. The first
    // captures only values; the second copies that snapshot and releases it.
    // SAFETY: with a null buffer and no capacity the reader writes nothing.
    let required = unsafe { read(std::ptr::null_mut(), 0) };
    if !(1..=MAX_RESPONSE_BYTES).contains(&required) {
        return Err(InputHandlerInspectionError::InvalidSnapshotLength { length: required });
    }
    let mut bytes = vec![0; required as usize];
    // SAFETY: `bytes` holds `required` writable bytes, the capacity passed.
    let copied = unsafe { read(bytes.as_mut_ptr(), required) };
    if copied != required {
        return Err(InputHandlerInspectionError::SnapshotLengthChanged {
            expected: required,
            actual: copied,
        });
    }
    serde_json::from_slice(&bytes).map_err(InputHandlerInspectionError::InvalidSnapshot)
}

#[cfg(test)]
#[path = "../../tests/hosting/input_handlers.rs"]
mod tests;
