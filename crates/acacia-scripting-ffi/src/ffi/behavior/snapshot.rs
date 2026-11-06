use acacia_behavior::BehaviorSnapshot;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::access::{owner, with_instance};

const SNAPSHOT_MAGIC: &[u8; 4] = b"ACBS";
const SNAPSHOT_V1: u16 = 1;

pub(super) fn encode_snapshot(
    graph_revision: u64,
    snapshot: &BehaviorSnapshot,
) -> Result<Vec<u8>, StatusCode> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(SNAPSHOT_MAGIC);
    bytes.extend_from_slice(&SNAPSHOT_V1.to_le_bytes());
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
        return Err(snapshot_error(
            "behavior snapshot exceeds the wire size limit",
        ));
    }
    Ok(bytes)
}

fn push_count(bytes: &mut Vec<u8>, count: usize, label: &str) -> Result<(), StatusCode> {
    let count = u32::try_from(count)
        .map_err(|_| snapshot_error(&format!("behavior snapshot {label} count is too large")))?;
    bytes.extend_from_slice(&count.to_le_bytes());
    Ok(())
}

fn push_string(bytes: &mut Vec<u8>, value: &str) -> Result<(), StatusCode> {
    let length = u32::try_from(value.len())
        .map_err(|_| snapshot_error("behavior snapshot string is too large"))?;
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

/// # Safety
///
/// `out_len` must point to a writable `i32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_behavior_snapshot_len(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    out_len: *mut i32,
) -> StatusCode {
    if out_len.is_null() {
        set_last_error("behavior snapshot length output pointer is null");
        return StatusCode::InvalidArgument;
    }
    unsafe { out_len.write(0) };
    match capture_snapshot(entity, script_type_id, attachment_identity, handle) {
        Ok(bytes) => {
            unsafe { out_len.write(bytes.len() as i32) };
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// # Safety
///
/// `buffer` must point to at least `buffer_len` writable bytes. `out_written`
/// must point to a writable `i32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_behavior_snapshot_copy(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    buffer: *mut u8,
    buffer_len: i32,
    out_written: *mut i32,
) -> StatusCode {
    if out_written.is_null() {
        set_last_error("behavior snapshot written output pointer is null");
        return StatusCode::InvalidArgument;
    }
    unsafe { out_written.write(0) };
    if buffer_len < 0 {
        set_last_error("behavior snapshot buffer length must be non-negative");
        return StatusCode::InvalidArgument;
    }
    let bytes = match capture_snapshot(entity, script_type_id, attachment_identity, handle) {
        Ok(bytes) => bytes,
        Err(status) => return status,
    };
    if buffer.is_null() {
        set_last_error("behavior snapshot buffer pointer is null");
        return StatusCode::InvalidArgument;
    }
    if (buffer_len as usize) < bytes.len() {
        set_last_error("behavior snapshot buffer is too small");
        return StatusCode::InvalidArgument;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len());
        out_written.write(bytes.len() as i32);
    }
    StatusCode::Ok
}
