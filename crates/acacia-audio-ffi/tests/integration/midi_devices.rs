use acacia_audio_ffi::ffi_types::{
    FfiMidiAccessStatus, FfiMidiDecoderStatus, FfiMidiInputInfo, FfiMidiInputStatus,
    FfiMidiOutputStatus, FfiMidiQueueStatus,
};
use acacia_audio_ffi::*;
use acacia_scripting_core::{StatusCode, abi::Out};

use super::support::kept;

const DECODER_IDLE: FfiMidiDecoderStatus = FfiMidiDecoderStatus {
    messages: 0,
    malformed: 0,
    oversized: 0,
    partial_bytes: 0,
};

const QUEUE_IDLE: FfiMidiQueueStatus = FfiMidiQueueStatus {
    pending_bytes: 0,
    accepted: 0,
    dispatched: 0,
    cancelled: 0,
    rejected: 0,
    late: 0,
    pending: 0,
    active: 0,
};

/// An input status no export writes: its 99 drops show a failed call left it
/// alone.
const NO_INPUT_STATUS: FfiMidiInputStatus = FfiMidiInputStatus {
    decoder: DECODER_IDLE,
    dropped: 99,
    buffered_bytes: 0,
    buffered: 0,
    flags: 0,
};

/// An output status no export writes: its 99 sends show a failed call left it
/// alone.
const NO_OUTPUT_STATUS: FfiMidiOutputStatus = FfiMidiOutputStatus {
    queue: QUEUE_IDLE,
    sent: 99,
    failed: 0,
    flags: 0,
};

/// Input info no export writes: its 99 bytes show a short read left it alone.
const NO_INPUT_INFO: FfiMidiInputInfo = FfiMidiInputInfo {
    timestamp_micros: 0,
    dsp_sample: 0,
    byte_count: 99,
    clock_paused: 0,
};

#[test]
fn midi_access_snapshot_is_owned_and_world_independent() {
    let mut info = FfiMidiAccessStatus {
        state: 99,
        sysex_enabled: 99,
    };
    let mut snapshot = 0;
    assert_eq!(
        acacia_audio_midi_access_snapshot(Out::from(&mut info), Out::from(&mut snapshot)),
        StatusCode::Ok
    );
    assert!(info.state <= 5);
    // SAFETY: a null destination with zero capacity is a size query.
    let count = unsafe { acacia_audio_midi_access_error(snapshot, std::ptr::null_mut(), 0) };
    assert!(count >= 0);
    let mut text = vec![0; count as usize];
    // SAFETY: `text` holds `count` writable bytes.
    let copied = unsafe { acacia_audio_midi_access_error(snapshot, text.as_mut_ptr(), count) };
    assert_eq!(copied, count);
    assert_eq!(acacia_audio_midi_release(snapshot), StatusCode::Ok);
    // SAFETY: a null destination with zero capacity is a size query.
    let released = unsafe { acacia_audio_midi_access_error(snapshot, std::ptr::null_mut(), 0) };
    assert_eq!(released, -1);
    assert_eq!(
        acacia_audio_midi_request_access(2),
        StatusCode::InvalidArgument
    );
}

#[test]
fn midi_device_ffi_rejects_invalid_pointers_directions_and_worlds() {
    let mut id = 99;
    let mut count = 99;
    assert_eq!(
        acacia_audio_midi_ports_snapshot(2, Out::from(&mut id), Out::from(&mut count)),
        StatusCode::InvalidArgument
    );
    assert_eq!((id, count), (99, 99));
    // SAFETY: the port ID is seven readable bytes.
    let code =
        unsafe { acacia_audio_midi_input_open(b"missing".as_ptr(), 7, 2, 16, Out::from(&mut id)) };
    assert_eq!(code, StatusCode::InvalidArgument);
    // SAFETY: the port ID is seven readable bytes.
    let code =
        unsafe { acacia_audio_midi_output_open(b"missing".as_ptr(), 7, 2, 16, Out::from(&mut id)) };
    assert_eq!(code, StatusCode::InvalidArgument);
    assert_eq!(id, 99);
    // SAFETY: a null port is refused before anything is read.
    let code =
        unsafe { acacia_audio_midi_input_open(std::ptr::null(), 7, 2, 16, Out::from(&mut id)) };
    assert_eq!(code, StatusCode::InvalidArgument);
    // SAFETY: the port ID is one readable byte.
    let code = unsafe { acacia_audio_midi_output_open(b"x".as_ptr(), 1, 2, 16, Out::null()) };
    assert_eq!(code, StatusCode::InvalidArgument);
    let (code, input) = kept(NO_INPUT_STATUS, |out| {
        acacia_audio_midi_input_status(id, out)
    });
    assert_eq!(code, StatusCode::InvalidArgument);
    let (code, output) = kept(NO_OUTPUT_STATUS, |out| {
        acacia_audio_midi_output_status(id, out)
    });
    assert_eq!(code, StatusCode::InvalidArgument);
    assert_eq!((input.dropped, output.sent), (99, 99));
    assert_eq!(acacia_audio_midi_input_next_bytes(id), -1);
    assert_eq!(acacia_audio_midi_output_cancel(id, 0), 255);
    assert_eq!(acacia_audio_midi_output_clear(id), -1);
    assert_eq!(
        acacia_audio_midi_device_close(id),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_audio_midi_device_release(id),
        StatusCode::InvalidArgument
    );
    let mut info = NO_INPUT_INFO;
    // SAFETY: a null destination with nonzero capacity is refused before
    // anything is written.
    let read =
        unsafe { acacia_audio_midi_input_read(id, std::ptr::null_mut(), 1, Out::from(&mut info)) };
    assert_eq!(read, -1);
    assert_eq!(info.byte_count, 99);
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[path = "midi_native.rs"]
mod native;
