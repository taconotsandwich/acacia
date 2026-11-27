use acacia_app::App;
use acacia_audio::{AudioClock, AudioConfig, AudioPlugin, AudioState};
use acacia_audio_ffi::ffi_types::{
    FfiMidiDecodeResult, FfiMidiDecoderStatus, FfiMidiDispatchInfo, FfiMidiQueueStatus,
};
use acacia_audio_ffi::*;
use acacia_loader::AssetLoaderPlugin;
use acacia_scripting_core::{StatusCode, abi::Out, ffi::world_ptr::enter_world};

use super::support::{kept, written};

/// A decode result no export writes, to see that a failed read left it alone.
const NO_RESULT: FfiMidiDecodeResult = FfiMidiDecodeResult {
    consumed: 99,
    byte_count: 99,
};

/// Dispatch info no export writes, to see that a short read left it alone.
const NO_DISPATCH: FfiMidiDispatchInfo = FfiMidiDispatchInfo {
    id: 99,
    scheduled_sample: 0,
    actual_sample: 0,
    byte_count: 0,
};

const NO_DECODER_STATUS: FfiMidiDecoderStatus = FfiMidiDecoderStatus {
    messages: 0,
    malformed: 0,
    oversized: 0,
    partial_bytes: 0,
};

const NO_QUEUE_STATUS: FfiMidiQueueStatus = FfiMidiQueueStatus {
    pending_bytes: 0,
    accepted: 0,
    dispatched: 0,
    cancelled: 0,
    rejected: 0,
    late: 0,
    pending: 0,
    active: 0,
};

fn app() -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig::default());
    app.add_plugin(AudioPlugin::without_output());
    app
}

fn decoder(limit: u32) -> u64 {
    written(|out| acacia_audio_midi_decoder_create(limit, out)).unwrap()
}

/// The status a decoder read returned and the result it left, starting from
/// `NO_RESULT`.
fn read(id: u64, bytes: &[u8], buffer: &mut [u8]) -> (StatusCode, FfiMidiDecodeResult) {
    kept(NO_RESULT, |result| {
        // SAFETY: `bytes` and `buffer` are live, disjoint slices of the
        // lengths passed with them.
        unsafe {
            acacia_audio_midi_decoder_read(
                id,
                bytes.as_ptr(),
                bytes.len() as i32,
                buffer.as_mut_ptr(),
                buffer.len() as i32,
                result,
            )
        }
    })
}

fn decode(id: u64, mut bytes: &[u8], capacity: usize) -> Vec<Vec<u8>> {
    let mut messages = Vec::new();
    let mut buffer = vec![0xa5; capacity];
    while !bytes.is_empty() {
        let (code, result) = read(id, bytes, &mut buffer);
        assert_eq!(code, StatusCode::Ok);
        assert!(result.consumed > 0);
        bytes = &bytes[result.consumed as usize..];
        if result.byte_count > 0 {
            messages.push(buffer[..result.byte_count as usize].to_vec());
        }
    }
    messages
}

#[test]
fn midi_decoder_preserves_fragmentation_running_status_and_realtime() {
    let id = decoder(8);
    assert!(decode(id, &[0x90, 60], 8).is_empty());
    assert_eq!(
        decode(id, &[0xf8, 100, 61, 101], 8),
        [vec![0xf8], vec![0x90, 60, 100], vec![0x90, 61, 101]]
    );
    assert!(decode(id, &[0xf0, 1, 2], 8).is_empty());
    assert_eq!(
        decode(id, &[0xfa, 3, 0xf7], 8),
        [vec![0xfa], vec![0xf0, 1, 2, 3, 0xf7]]
    );
    assert!(decode(id, &[0xf0, 1, 2, 3, 4, 5, 6, 7, 8, 0xf7], 8).is_empty());
    assert!(decode(id, &[0x90, 60], 8).is_empty());
    assert_eq!(acacia_audio_midi_decoder_reset(id), StatusCode::Ok);
    let (code, counters) = kept(NO_DECODER_STATUS, |out| {
        acacia_audio_midi_decoder_status(id, out)
    });
    assert_eq!(code, StatusCode::Ok);
    assert_eq!(
        (
            counters.messages,
            counters.oversized,
            counters.malformed,
            counters.partial_bytes
        ),
        (5, 1, 1, 0)
    );
    assert_eq!(acacia_audio_midi_release(id), StatusCode::Ok);
    let (code, after) = kept(counters, |out| acacia_audio_midi_decoder_status(id, out));
    assert_eq!(code, StatusCode::InvalidArgument);
    assert_eq!(after.messages, 5);
}

#[test]
fn midi_decoder_rejects_short_and_null_buffers_without_consuming() {
    let id = decoder(8);
    let input = [0x90, 60, 100];
    let mut output = [0xa5; 8];
    for (data, length, capacity) in [
        (input.as_ptr(), 3, 7),
        (std::ptr::null(), 3, 8),
        (input.as_ptr(), -1, 8),
    ] {
        let (code, result) = kept(NO_RESULT, |result| {
            // SAFETY: `output` holds eight writable bytes and a non-null
            // `data` points at `input`; the null data and the negative length
            // are refused before anything is read.
            unsafe {
                acacia_audio_midi_decoder_read(
                    id,
                    data,
                    length,
                    output.as_mut_ptr(),
                    capacity,
                    result,
                )
            }
        });
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(result.consumed, 99);
        assert_eq!(output, [0xa5; 8]);
    }
    // SAFETY: `input` holds three readable bytes and `output` eight writable
    // ones.
    let code = unsafe {
        acacia_audio_midi_decoder_read(id, input.as_ptr(), 3, output.as_mut_ptr(), 8, Out::null())
    };
    assert_eq!(code, StatusCode::InvalidArgument);
    assert_eq!(decode(id, &input, 8), [input.to_vec()]);
    assert_eq!(acacia_audio_midi_release(id), StatusCode::Ok);
    assert_eq!(acacia_audio_midi_release(id), StatusCode::InvalidArgument);
}

fn scheduler(capacity: u32, bytes: u32) -> u64 {
    written(|out| acacia_audio_midi_scheduler_create(capacity, bytes, out)).unwrap()
}

/// The status a schedule call returned and the ID it left, starting from 99.
fn schedule_kept(id: u64, kind: u8, time: u64, message: &[u8]) -> (StatusCode, u64) {
    kept(99, |out| {
        // SAFETY: `message` is a live slice of the length passed with it.
        unsafe {
            acacia_audio_midi_scheduler_schedule(
                id,
                kind,
                time,
                message.as_ptr(),
                message.len() as i32,
                out,
            )
        }
    })
}

fn schedule(id: u64, sample: u64, message: &[u8]) -> u64 {
    let (code, scheduled) = schedule_kept(id, 0, sample, message);
    assert_eq!(code, StatusCode::Ok);
    scheduled
}

fn status(id: u64) -> FfiMidiQueueStatus {
    let (code, counters) = kept(NO_QUEUE_STATUS, |out| {
        acacia_audio_midi_scheduler_status(id, out)
    });
    assert_eq!(code, StatusCode::Ok);
    counters
}

/// What a scheduler read returned into `out` and `info`.
fn read_due(id: u64, out: &mut [u8], info: &mut FfiMidiDispatchInfo) -> i32 {
    // SAFETY: `out` is a live slice of the length passed with it.
    unsafe {
        acacia_audio_midi_scheduler_read(id, out.as_mut_ptr(), out.len() as i32, Out::from(info))
    }
}

#[test]
fn midi_scheduling_preserves_bounds_order_pause_and_short_reads() {
    let mut app = app();
    let clock = app.world.resource::<AudioClock>().0.clone();
    enter_world(&mut app.world, |_| {
        let id = scheduler(2, 6);
        let first = schedule(id, 10, &[0x90, 60, 100]);
        let second = schedule(id, 10, &[0x90, 61, 100]);
        assert_eq!(
            schedule_kept(id, 0, 0, &[0xf8]),
            (StatusCode::InvalidArgument, 99)
        );
        assert_eq!(status(id).rejected, 1);
        clock.advance(11);
        let mut info = NO_DISPATCH;
        let mut out = [0xa5; 3];
        clock.set_paused(true);
        assert_eq!(read_due(id, &mut out, &mut info), 0);
        clock.set_paused(false);
        // SAFETY: a null destination with zero capacity is a size query.
        let required = unsafe {
            acacia_audio_midi_scheduler_read(id, std::ptr::null_mut(), 0, Out::from(&mut info))
        };
        assert_eq!(required, 3);
        assert_eq!(read_due(id, &mut out[..2], &mut info), 3);
        assert_eq!(info.id, 99);
        assert_eq!(out, [0xa5; 3]);
        assert_eq!((status(id).pending, status(id).dispatched), (2, 0));
        // SAFETY: `out` holds three writable bytes.
        let missing_info =
            unsafe { acacia_audio_midi_scheduler_read(id, out.as_mut_ptr(), 3, Out::null()) };
        assert_eq!(missing_info, -1);
        assert_eq!(read_due(id, &mut out, &mut info), 3);
        assert_eq!(
            (info.id, info.scheduled_sample, info.actual_sample),
            (first, 10, 11)
        );
        assert_eq!(out, [0x90, 60, 100]);
        assert_eq!(status(id).late, 1);
        assert_eq!(acacia_audio_midi_scheduler_cancel(id, first), 0);
        assert_eq!(acacia_audio_midi_scheduler_cancel(id, second), 1);
        schedule(id, 20, &[0xf8]);
        assert_eq!(acacia_audio_midi_scheduler_clear(id), 1);
        assert_eq!(status(id).cancelled, 2);
        assert_eq!(acacia_audio_midi_release(id), StatusCode::Ok);
        assert_eq!(acacia_audio_midi_scheduler_cancel(id, second), 255);
    })
    .expect("no world is bound");
}

#[test]
fn midi_musical_schedules_retain_tempo_and_reject_retired_runtime() {
    let mut app = app();
    enter_world(&mut app.world, |scope| {
        let id = scheduler(2, 32);
        let beat = written(|out| acacia_audio_clock_schedule_beat(0.01, out)).unwrap();
        assert_eq!(schedule_kept(id, 1, beat, &[0xf8]).0, StatusCode::Ok);
        assert_eq!(acacia_audio_schedule_release(beat), StatusCode::Ok);
        assert_eq!(acacia_audio_clock_set_bpm(60.0), StatusCode::Ok);
        scope.with_mut(|world| world.resource::<AudioState>().render(240).unwrap());
        let mut info = NO_DISPATCH;
        let mut out = [0; 1];
        assert_eq!(read_due(id, &mut out, &mut info), 0);
        scope.with_mut(|world| world.resource::<AudioState>().render(240).unwrap());
        assert_eq!(read_due(id, &mut out, &mut info), 1);
        assert_eq!((info.scheduled_sample, info.actual_sample), (480, 480));
        assert!(scope.with_mut(|world| world.resource::<AudioState>().request_stop_all()));
        assert_eq!(status(id).active, 0);
        assert_eq!(read_due(id, &mut out, &mut info), -1);
        assert_eq!(acacia_audio_midi_release(id), StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn midi_abi_validates_messages_types_and_missing_world() {
    for bytes in [&[][..], &[0x90, 60], &[0xf9], &[0xf0, 0x80, 0xf7]] {
        // SAFETY: `bytes` is a live slice of the length passed with it.
        let code =
            unsafe { acacia_audio_midi_message_validate(bytes.as_ptr(), bytes.len() as i32) };
        assert_eq!(code, StatusCode::InvalidArgument);
    }
    // SAFETY: the message is one readable byte.
    let code = unsafe { acacia_audio_midi_message_validate([0xf6].as_ptr(), 1) };
    assert_eq!(code, StatusCode::Ok);
    let decoder = decoder(8);
    assert_eq!(acacia_audio_midi_scheduler_clear(decoder), -1);
    assert_eq!(acacia_audio_midi_release(decoder), StatusCode::Ok);
    let (code, id) = kept(99, |out| acacia_audio_midi_scheduler_create(2, 8, out));
    assert_ne!(code, StatusCode::Ok);
    assert_eq!(id, 99);
}

#[test]
fn midi_scheduler_ffi_budget_rejection_preserves_pending_messages_and_outputs() {
    let mut app = app();
    let memory = app.world.resource::<AudioState>().memory();
    let category = Some(acacia_audio::AudioMemoryCategory::Dsp);
    let baseline = memory.usage(category).reserved_bytes;
    enter_world(&mut app.world, |_| {
        memory.set_limit(category, baseline).unwrap();
        let (code, id) = kept(99, |out| acacia_audio_midi_scheduler_create(4, 12, out));
        assert_eq!((code, id), (StatusCode::PoolFull, 99));
        memory.set_limit(category, u64::MAX).unwrap();
        let id = scheduler(4, 12);
        let slots = memory.usage(category).reserved_bytes;
        assert!(slots > baseline);
        memory.set_limit(category, slots + 2).unwrap();
        assert_eq!(
            schedule_kept(id, 0, 0, &[0x90, 60, 100]),
            (StatusCode::PoolFull, 99)
        );
        assert_eq!(status(id).pending, 0);
        assert_eq!(memory.usage(category).reserved_bytes, slots);
        memory.set_limit(category, slots + 3).unwrap();
        schedule(id, 0, &[0x90, 61, 100]);
        let mut info = NO_DISPATCH;
        let mut bytes = [0; 3];
        assert_eq!(read_due(id, &mut bytes[..2], &mut info), 3);
        assert_eq!(memory.usage(category).reserved_bytes, slots + 3);
        assert_eq!(status(id).pending, 1);
        assert_eq!(read_due(id, &mut bytes, &mut info), 3);
        assert_eq!(bytes, [0x90, 61, 100]);
        assert_eq!(memory.usage(category).reserved_bytes, slots);
        assert_eq!(acacia_audio_midi_release(id), StatusCode::Ok);
        assert_eq!(memory.usage(category).reserved_bytes, baseline);
    })
    .expect("no world is bound");
}
