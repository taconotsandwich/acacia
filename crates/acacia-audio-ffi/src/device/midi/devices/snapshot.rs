use super::*;
use crate::ffi_types::FfiMidiAccessStatus;
use acacia_audio_midi_io::{MidiAccessState, MidiAccessStatus, MidiDevices};
pub(crate) enum Snapshot {
    Access(MidiAccessStatus),
    Ports(Vec<MidiPortInfo>),
}

/// Writes the access status to `out` and a stable snapshot handle of it to
/// `snapshot`, independent of any audio world.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_access_snapshot(
    out: Out<'_, FfiMidiAccessStatus>,
    snapshot: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        if snapshot.is_null() {
            return report("snapshot", ArgError::Null { len: None });
        }
        let status = MidiDevices::access_status();
        let info = FfiMidiAccessStatus {
            state: match status.state {
                MidiAccessState::Unsupported => 0,
                MidiAccessState::Undetermined => 1,
                MidiAccessState::Pending => 2,
                MidiAccessState::Granted => 3,
                MidiAccessState::Denied => 4,
                MidiAccessState::Failed => 5,
            },
            sysex_enabled: u8::from(status.sysex_enabled),
        };
        match super::super::insert(super::super::Entry::Snapshot(Snapshot::Access(status))) {
            Ok(id) => {
                out.write(info);
                snapshot.write(id);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Copies the snapshot's access error to `out` and returns its UTF-8 byte
/// count, or -1 on error. A null `out` is a size query.
///
/// # Safety
/// A non-null `out` must hold `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_access_error(snapshot: u64, out: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        super::super::change(snapshot, |entry| {
            let super::super::Entry::Snapshot(Snapshot::Access(status)) = entry else {
                return Err(value::invalid("MIDI handle is not an access snapshot"));
            };
            Ok(value::copy_text(status.last_error.as_deref().unwrap_or(""), out))
        })
        .unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_request_access(sysex: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if sysex > 1 {
            return value::invalid("MIDI SysEx access must be zero or one");
        }
        MidiDevices::request_access(sysex != 0).map_or_else(status_from_audio_error, |()| StatusCode::Ok)
    })
}

/// Freeze the current input (0) or output (1) list, writing its handle to
/// `out` and its length to `count`. Enumeration does not prompt. Release the
/// handle with midi_release.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_ports_snapshot(
    direction: u8,
    out: Out<'_, u64>,
    count: Out<'_, u32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        if count.is_null() {
            return report("count", ArgError::Null { len: None });
        }
        let ports = match direction {
            0 => MidiDevices::inputs(),
            1 => MidiDevices::outputs(),
            _ => return value::invalid("invalid MIDI port direction"),
        };
        let result = ports.map_err(status_from_audio_error).and_then(|ports| {
            let count =
                u32::try_from(ports.len()).map_err(|_| value::invalid("MIDI port list exceeds ABI capacity"))?;
            let id = super::super::insert(super::super::Entry::Snapshot(Snapshot::Ports(ports)))?;
            Ok((id, count))
        });
        match result {
            Ok((id, length)) => {
                out.write(id);
                count.write(length);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Field 0 is the port ID, 1 its name. Metadata remains stable until release.
/// Returns the text's UTF-8 byte count, or -1 on error; a null `out` is a size
/// query.
///
/// # Safety
/// A non-null `out` must hold `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_port_text(
    snapshot: u64,
    index: u32,
    field: u8,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        super::super::change(snapshot, |entry| {
            let super::super::Entry::Snapshot(Snapshot::Ports(ports)) = entry else {
                return Err(value::invalid("MIDI handle is not a port list"));
            };
            let port = ports
                .get(index as usize)
                .ok_or_else(|| value::invalid("MIDI port index is out of range"))?;
            let text = match field {
                0 => &port.id,
                1 => &port.name,
                _ => return Err(value::invalid("invalid MIDI port field")),
            };
            Ok(value::copy_text(text, out))
        })
        .unwrap_or(-1)
    })
}
