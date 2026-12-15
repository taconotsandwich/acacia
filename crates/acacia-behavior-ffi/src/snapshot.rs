use acacia_behavior::BehaviorSnapshot;
use acacia_scripting_core::abi::{ArgError, Out, copy_exact, out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::access::{owner, with_instance};

const SNAPSHOT_MAGIC: &[u8; 4] = b"ACBS";
pub(super) const SNAPSHOT_VERSION: u16 = 0;

pub(super) fn encode_snapshot(graph_revision: u64, snapshot: &BehaviorSnapshot) -> Result<Vec<u8>, StatusCode> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(SNAPSHOT_MAGIC);
    bytes.extend_from_slice(&SNAPSHOT_VERSION.to_le_bytes());
    bytes.extend_from_slice(&0_u16.to_le_bytes());
    bytes.extend_from_slice(&graph_revision.to_le_bytes());
    push_nullable_string(&mut bytes, snapshot.current_state())?;
    push_nullable_string(&mut bytes, snapshot.previous_state())?;
    bytes.push(snapshot.status() as u8);

    push_count(&mut bytes, snapshot.active_path().len(), "active path")?;
    for path in snapshot.active_path() {
        push_string(&mut bytes, path)?;
    }

    push_count(&mut bytes, snapshot.node_statuses().len(), "node status")?;
    for node in snapshot.node_statuses() {
        push_string(&mut bytes, node.path())?;
        bytes.push(node.kind() as u8);
        bytes.push(node.status() as u8);
    }

    push_count(&mut bytes, snapshot.active_delays().len(), "active delay")?;
    for delay in snapshot.active_delays() {
        push_string(&mut bytes, delay.region())?;
        push_string(&mut bytes, delay.from_state())?;
        push_string(&mut bytes, delay.to_state())?;
        bytes.extend_from_slice(&delay.elapsed().to_le_bytes());
        bytes.extend_from_slice(&delay.delay().to_le_bytes());
    }
    if i32::try_from(bytes.len()).is_err() {
        return Err(snapshot_error("behavior snapshot exceeds the wire size limit"));
    }
    Ok(bytes)
}

fn push_count(bytes: &mut Vec<u8>, count: usize, label: &str) -> Result<(), StatusCode> {
    let count =
        u32::try_from(count).map_err(|_| snapshot_error(&format!("behavior snapshot {label} count is too large")))?;
    bytes.extend_from_slice(&count.to_le_bytes());
    Ok(())
}

fn push_string(bytes: &mut Vec<u8>, value: &str) -> Result<(), StatusCode> {
    let length = u32::try_from(value.len()).map_err(|_| snapshot_error("behavior snapshot string is too large"))?;
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(value.as_bytes());
    Ok(())
}

fn push_nullable_string(bytes: &mut Vec<u8>, value: Option<&str>) -> Result<(), StatusCode> {
    match value {
        Some(value) => {
            bytes.push(1);
            push_string(bytes, value)
        }
        None => {
            bytes.push(0);
            Ok(())
        }
    }
}

fn snapshot_error(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InternalError
}

fn capture_snapshot(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
) -> Result<Vec<u8>, StatusCode> {
    let owner = owner(entity, script_type_id, attachment_identity);
    with_instance(owner, handle, |vm| {
        encode_snapshot(vm.graph_revision(), &vm.capture_snapshot())
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_snapshot_len(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    out_len: Out<'_, i32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_len.is_null() {
            return report("out_len", ArgError::Null { len: None });
        }
        let mut out_len = out_len;
        out_len.reborrow().write(0);
        match capture_snapshot(entity, script_type_id, attachment_identity, handle) {
            Ok(bytes) => {
                out_len.write(bytes.len() as i32);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// # Safety
///
/// `buffer` points to `buffer_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_behavior_snapshot_copy(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    buffer: *mut u8,
    buffer_len: i32,
    out_written: Out<'_, i32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_written.is_null() {
            return report("out_written", ArgError::Null { len: None });
        }
        let mut out_written = out_written;
        out_written.reborrow().write(0);
        // SAFETY: C# passes `buffer` as `buffer_len` writable bytes.
        let buffer = unsafe { out_slice(buffer, buffer_len) };
        // A bad length is refused before the snapshot is taken, a bad pointer after.
        if let Err(err @ ArgError::NegativeLength { .. }) = buffer {
            return report("buffer", err);
        }
        let bytes = match capture_snapshot(entity, script_type_id, attachment_identity, handle) {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        let buffer = match buffer {
            Ok(buffer) => buffer,
            Err(err) => return report("buffer", err),
        };
        if !copy_exact(buffer, &bytes).is_complete() {
            set_last_error("behavior snapshot buffer is too small");
            return StatusCode::InvalidArgument;
        }
        out_written.write(bytes.len() as i32);
        StatusCode::Ok
    })
}
