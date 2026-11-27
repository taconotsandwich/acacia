use acacia_app::App;
use acacia_audio::{AudioClock, AudioConfig, AudioPlugin, AudioState};
use acacia_audio_ffi::ffi_types::{
    FfiAudioMemoryUsage, FfiMidiFileDispatchInfo, FfiMidiFileEventInfo, FfiMidiFileInfo,
    FfiMidiFilePlaybackStatus, FfiMidiFileTimedInfo, FfiMidiFileTimelineInfo, FfiMidiFileTrackInfo,
};
use acacia_audio_ffi::*;
use acacia_loader::AssetLoaderPlugin;
use acacia_scripting_core::{StatusCode, abi::Out, ffi::world_ptr::enter_world};

use super::support::{independent_memory, kept, written};

/// File info no export writes: its 99 tracks show a failed call left it alone.
const NO_FILE_INFO: FfiMidiFileInfo = FfiMidiFileInfo {
    division: 0,
    tracks: 99,
    sequences: 0,
    format: 0,
};

const NO_TRACK_INFO: FfiMidiFileTrackInfo = FfiMidiFileTrackInfo {
    duration_ticks: 0,
    event_count: 0,
};

/// Event info no export writes: its tick 99 shows a failed call left it alone.
const NO_EVENT: FfiMidiFileEventInfo = FfiMidiFileEventInfo {
    tick: 99,
    byte_count: 0,
    kind: 0,
    detail: 0,
};

const NO_TIMED: FfiMidiFileTimedInfo = FfiMidiFileTimedInfo {
    sample: 99,
    event: NO_EVENT,
    track: 0,
};

/// Dispatch info no export writes: its iteration 99 shows a call left it
/// alone.
const NO_DISPATCH: FfiMidiFileDispatchInfo = FfiMidiFileDispatchInfo {
    scheduled_sample: 0,
    actual_sample: 0,
    iteration: 99,
    timed: NO_TIMED,
};

const NO_PLAYBACK_STATUS: FfiMidiFilePlaybackStatus = FfiMidiFilePlaybackStatus {
    position_frame: 0,
    iteration: 0,
    dispatched: 0,
    late: 0,
    flags: 0,
};

const NO_TIMELINE_INFO: FfiMidiFileTimelineInfo = FfiMidiFileTimelineInfo {
    duration_frames: 0,
    sample_rate: 0,
    event_count: 0,
    sequence: 0,
};

struct Handle(u64);
impl Drop for Handle {
    fn drop(&mut self) {
        assert_eq!(acacia_audio_midi_release(self.0), StatusCode::Ok);
    }
}

fn bytes(track: &[u8]) -> Vec<u8> {
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk".to_vec();
    bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
    bytes.extend_from_slice(track);
    bytes
}

/// Parse `bytes` under the memory owner `memory`.
fn parse(memory: u64, bytes: &[u8], out: Out<'_, u64>) -> StatusCode {
    // SAFETY: `bytes` is a live slice of the length passed with it.
    unsafe {
        acacia_audio_midi_file_parse(memory, bytes.as_ptr(), bytes.len() as i32, 4096, 64, 1, out)
    }
}

fn file(track: &[u8]) -> Handle {
    let bytes = bytes(track);
    let id = written(|out| parse(independent_memory().0, &bytes, out));
    Handle(id.unwrap())
}

fn notes() -> Handle {
    file(&[0, 0x90, 60, 100, 96, 0x80, 60, 0, 96, 0xff, 0x2f, 0])
}

#[test]
fn midi_file_memory_admission_preserves_handles_and_timeline_lifetime() {
    let memory = independent_memory();
    let bytes = bytes(&[0, 0x90, 60, 100, 96, 0xff, 0x2f, 0]);
    let usage = || {
        let blank = FfiAudioMemoryUsage {
            limit_bytes: 0,
            reserved_bytes: 0,
            peak_bytes: 0,
            rejected_allocations: 0,
        };
        let (status, value) = kept(blank, |out| acacia_audio_memory_usage(memory.0, -1, out));
        assert_eq!(status, StatusCode::Ok);
        value.reserved_bytes
    };
    assert_eq!(
        acacia_audio_set_memory_limit(memory.0, -1, 0),
        StatusCode::Ok
    );
    assert_eq!(
        kept(99, |out| parse(memory.0, &bytes, out)),
        (StatusCode::PoolFull, 99)
    );
    assert_eq!(usage(), 0);
    assert_eq!(
        acacia_audio_set_memory_limit(memory.0, -1, u64::MAX),
        StatusCode::Ok
    );
    let file = Handle(written(|out| parse(memory.0, &bytes, out)).unwrap());
    let retained = usage();
    assert!(retained > 0);
    assert_eq!(
        acacia_audio_set_memory_limit(memory.0, -1, retained),
        StatusCode::Ok
    );
    assert_eq!(
        kept(99, |out| acacia_audio_midi_file_timeline_create(
            file.0, 0, 48_000, out
        )),
        (StatusCode::PoolFull, 99)
    );
    assert_eq!(usage(), retained);
    assert_eq!(
        acacia_audio_set_memory_limit(memory.0, -1, u64::MAX),
        StatusCode::Ok
    );
    let timeline = timeline(&file, 48_000);
    let total = usage();
    assert!(total > retained);
    drop(file);
    assert_eq!(usage(), total);
    drop(timeline);
    assert_eq!(usage(), 0);
    drop(memory);
    assert_eq!(
        kept(99, |out| parse(0, &bytes, out)),
        (StatusCode::InvalidArgument, 99)
    );
}

fn timeline(file: &Handle, rate: u32) -> Handle {
    let id = written(|out| acacia_audio_midi_file_timeline_create(file.0, 0, rate, out));
    Handle(id.unwrap())
}

fn playback(timeline: &Handle, kind: u8, time: u64) -> Handle {
    let id = written(|out| acacia_audio_midi_file_playback_create(timeline.0, kind, time, out));
    Handle(id.unwrap())
}

fn status(id: &Handle) -> FfiMidiFilePlaybackStatus {
    let (code, status) = kept(NO_PLAYBACK_STATUS, |out| {
        acacia_audio_midi_file_playback_status(id.0, out)
    });
    assert_eq!(code, StatusCode::Ok);
    status
}

fn timeline_info(id: u64) -> (StatusCode, FfiMidiFileTimelineInfo) {
    kept(NO_TIMELINE_INFO, |out| {
        acacia_audio_midi_file_timeline_info(id, out)
    })
}

/// What a file event read returned into `out` and `info`.
fn read_event(
    file: u64,
    track: u16,
    index: u32,
    out: &mut [u8],
    info: &mut FfiMidiFileEventInfo,
) -> i32 {
    // SAFETY: `out` is a live slice of the length passed with it.
    unsafe {
        acacia_audio_midi_file_event(
            file,
            track,
            index,
            out.as_mut_ptr(),
            out.len() as i32,
            Out::from(info),
        )
    }
}

/// What a timeline event read returned into `out` and `info`.
fn read_timed(timeline: u64, index: u32, out: &mut [u8], info: &mut FfiMidiFileTimedInfo) -> i32 {
    // SAFETY: `out` is a live slice of the length passed with it.
    unsafe {
        acacia_audio_midi_file_timeline_event(
            timeline,
            index,
            out.as_mut_ptr(),
            out.len() as i32,
            Out::from(info),
        )
    }
}

/// What a playback read returned into `out` and `info`.
fn read(player: &Handle, out: &mut [u8], info: &mut FfiMidiFileDispatchInfo) -> i32 {
    // SAFETY: `out` is a live slice of the length passed with it.
    unsafe {
        acacia_audio_midi_file_playback_read(
            player.0,
            out.as_mut_ptr(),
            out.len() as i32,
            Out::from(info),
        )
    }
}

fn peek(player: &Handle, info: &mut FfiMidiFileDispatchInfo) -> i32 {
    acacia_audio_midi_file_playback_peek(player.0, Out::from(info))
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig::default());
    app.add_plugin(AudioPlugin::without_output());
    app
}

#[test]
fn midi_file_reads_preserve_payloads_and_independent_timeline_ownership() {
    let file = notes();
    let timeline = timeline(&file, 48_000);
    let (code, info) = kept(NO_FILE_INFO, |out| acacia_audio_midi_file_info(file.0, out));
    assert_eq!(code, StatusCode::Ok);
    assert_eq!(
        (info.format, info.division, info.tracks, info.sequences),
        (0, 96, 1, 1)
    );
    let (code, track) = kept(NO_TRACK_INFO, |out| {
        acacia_audio_midi_file_track_info(file.0, 0, out)
    });
    assert_eq!(code, StatusCode::Ok);
    assert_eq!((track.duration_ticks, track.event_count), (192, 3));
    let mut event = NO_EVENT;
    let mut out = [0xa5; 3];
    assert_eq!(read_event(file.0, 0, 0, &mut out[..2], &mut event), 3);
    assert_eq!((event.kind, event.byte_count, event.tick), (0, 3, 0));
    assert_eq!(out, [0xa5; 3]);
    assert_eq!(read_event(file.0, 0, 0, &mut out, &mut event), 3);
    assert_eq!(out, [0x90, 60, 100]);
    drop(file);
    let (code, info) = timeline_info(timeline.0);
    assert_eq!(code, StatusCode::Ok);
    assert_eq!(
        (
            info.duration_frames,
            info.sample_rate,
            info.event_count,
            info.sequence
        ),
        (48_000, 48_000, 3, 0)
    );
    let mut timed = NO_TIMED;
    assert_eq!(read_timed(timeline.0, 1, &mut out, &mut timed), 3);
    assert_eq!(
        (timed.sample, timed.track, timed.event.tick),
        (24_000, 0, 96)
    );
    assert_eq!(out, [0x80, 60, 0]);
    // SAFETY: a null destination with zero capacity reads only the event info.
    let required = unsafe {
        acacia_audio_midi_file_timeline_event(
            timeline.0,
            2,
            std::ptr::null_mut(),
            0,
            Out::from(&mut timed),
        )
    };
    assert_eq!(required, 0);
    assert_eq!(
        (timed.event.kind, timed.event.detail, timed.event.byte_count),
        (2, 0x2f, 0)
    );
}

#[test]
fn midi_file_packet_and_meta_information_survives_the_abi() {
    let file = file(&[
        0, 0xf0, 1, 0x43, 96, 0xf7, 2, 1, 0xf7, 0, 0xff, 0x70, 2, 0xff, 0x80, 0, 0xff, 0x2f, 0,
    ]);
    let mut event = NO_EVENT;
    let mut out = [0; 2];
    for (index, kind, detail, tick, payload) in [
        (0, 1, 1, 0, &[0x43][..]),
        (1, 1, 0, 96, &[1, 0xf7][..]),
        (2, 2, 0x70, 96, &[0xff, 0x80][..]),
    ] {
        assert_eq!(
            read_event(file.0, 0, index, &mut out, &mut event),
            payload.len() as i32
        );
        assert_eq!((event.kind, event.detail, event.tick), (kind, detail, tick));
        assert_eq!(&out[..payload.len()], payload);
    }
}

#[test]
fn midi_file_playback_short_reads_pause_seek_loop_and_empty_end_events() {
    let mut app = app();
    let clock = app.world.resource::<AudioClock>().0.clone();
    enter_world(&mut app.world, |_| {
        let file = notes();
        let timeline = timeline(&file, 48_000);
        let player = playback(&timeline, 0, 10);
        drop((file, timeline));
        let mut info = NO_DISPATCH;
        assert_eq!(peek(&player, &mut info), 0);
        assert_eq!(info.iteration, 99);
        clock.advance(11);
        assert_eq!(peek(&player, &mut info), 1);
        assert_eq!(
            (
                info.scheduled_sample,
                info.actual_sample,
                info.timed.event.byte_count
            ),
            (10, 11, 3)
        );
        let mut out = [0xa5; 3];
        assert_eq!(read(&player, &mut out[..2], &mut info), 2);
        assert_eq!(out, [0xa5; 3]);
        assert_eq!(status(&player).dispatched, 0);
        assert_eq!(read(&player, &mut out, &mut info), 1);
        assert_eq!(out, [0x90, 60, 100]);
        assert_eq!((status(&player).dispatched, status(&player).late), (1, 1));
        assert_eq!(
            acacia_audio_midi_file_playback_pause(player.0, 1),
            StatusCode::Ok
        );
        clock.advance(100);
        assert_eq!(status(&player).position_frame, 1);
        assert_eq!(peek(&player, &mut info), 0);
        assert_eq!(
            acacia_audio_midi_file_playback_seek(player.0, 24_000),
            StatusCode::Ok
        );
        assert_eq!(status(&player).position_frame, 24_000);
        assert_eq!(
            acacia_audio_midi_file_playback_pause(player.0, 0),
            StatusCode::Ok
        );
        assert_eq!(read(&player, &mut out, &mut info), 1);
        assert_eq!((info.scheduled_sample, info.actual_sample), (111, 111));
        assert_eq!(out, [0x80, 60, 0]);
        assert_eq!(
            acacia_audio_midi_file_playback_loop(player.0, 1),
            StatusCode::Ok
        );
        clock.advance(24_000);
        // SAFETY: a null destination with zero capacity takes only an empty
        // event.
        let taken = unsafe {
            acacia_audio_midi_file_playback_read(
                player.0,
                std::ptr::null_mut(),
                0,
                Out::from(&mut info),
            )
        };
        assert_eq!(taken, 1);
        assert_eq!(
            (
                info.iteration,
                info.timed.event.detail,
                info.timed.event.byte_count
            ),
            (0, 0x2f, 0)
        );
        assert_eq!(read(&player, &mut out, &mut info), 1);
        assert_eq!(
            (info.iteration, info.scheduled_sample, info.actual_sample),
            (1, 24_111, 24_111)
        );
        assert_eq!(
            acacia_audio_midi_file_playback_loop(player.0, 0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_midi_file_playback_seek(player.0, 48_001),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_midi_file_playback_stop(player.0),
            StatusCode::Ok
        );
        assert_eq!(status(&player).flags & 0b1_1000, 0b1_1000);
        assert_eq!(peek(&player, &mut info), 0);
        assert_eq!(
            acacia_audio_midi_file_playback_seek(player.0, 0),
            StatusCode::InvalidArgument
        );
        let copy = written(|out| acacia_audio_midi_file_playback_timeline(player.0, out));
        let copy = Handle(copy.unwrap());
        drop(player);
        let (code, copied) = timeline_info(copy.0);
        assert_eq!(code, StatusCode::Ok);
        assert_eq!(copied.event_count, 3);
    })
    .expect("no world is bound");
}

#[test]
fn midi_file_musical_deadlines_follow_tempo_and_retire_with_runtime() {
    let mut app = app();
    enter_world(&mut app.world, |scope| {
        let file = notes();
        let timeline = timeline(&file, 48_000);
        let beat = written(|out| acacia_audio_clock_schedule_beat(0.01, out)).unwrap();
        let player = playback(&timeline, 1, beat);
        assert_eq!(acacia_audio_schedule_release(beat), StatusCode::Ok);
        assert_eq!(acacia_audio_clock_set_bpm(60.0), StatusCode::Ok);
        scope.with_mut(|world| world.resource::<AudioState>().render(240).unwrap());
        let mut info = NO_DISPATCH;
        assert_eq!(peek(&player, &mut info), 0);
        scope.with_mut(|world| world.resource::<AudioState>().render(240).unwrap());
        assert_eq!(peek(&player, &mut info), 1);
        assert_eq!((info.scheduled_sample, info.actual_sample), (480, 480));
        assert!(scope.with_mut(|world| world.resource::<AudioState>().request_stop_all()));
        assert_eq!(status(&player).flags & 1, 0);
        assert_eq!(peek(&player, &mut info), -1);
    })
    .expect("no world is bound");
}

#[test]
fn midi_file_abi_errors_leave_outputs_untouched_and_reject_wrong_handle_types() {
    let file = notes();
    let timeline = timeline(&file, 48_000);
    let bytes = bytes(&[0, 0xff, 0x2f, 0]);
    for (data, len, limit) in [
        (std::ptr::null(), 1, 4096),
        (bytes.as_ptr(), -1, 4096),
        (bytes.as_ptr(), bytes.len() as i32, 14),
    ] {
        let (code, id) = kept(99, |out| {
            // SAFETY: `data` is null or `bytes`, with a length no larger than
            // `bytes`.
            unsafe {
                acacia_audio_midi_file_parse(independent_memory().0, data, len, limit, 64, 1, out)
            }
        });
        assert_eq!((code, id), (StatusCode::InvalidArgument, 99));
    }
    for (sequence, rate) in [(1, 48_000), (0, 0)] {
        let (code, id) = kept(99, |out| {
            acacia_audio_midi_file_timeline_create(file.0, sequence, rate, out)
        });
        assert_eq!((code, id), (StatusCode::InvalidArgument, 99));
    }
    let (code, id) = kept(99, |out| {
        acacia_audio_midi_file_playback_create(timeline.0, 0, 0, out)
    });
    assert_eq!((code, id), (StatusCode::InternalError, 99));
    let (code, info) = kept(NO_FILE_INFO, |out| {
        acacia_audio_midi_file_info(timeline.0, out)
    });
    assert_eq!((code, info.tracks), (StatusCode::InvalidArgument, 99));
    let mut event = NO_EVENT;
    let mut buffer = [0xa5; 3];
    for (handle, track, index, data, capacity, null_info) in [
        (file.0, 0, 0, buffer.as_mut_ptr(), -1, false),
        (file.0, 0, 0, std::ptr::null_mut(), 3, false),
        (file.0, 0, 0, buffer.as_mut_ptr(), 3, true),
        (file.0, 1, 0, buffer.as_mut_ptr(), 3, false),
        (file.0, 0, 3, buffer.as_mut_ptr(), 3, false),
        (timeline.0, 0, 0, buffer.as_mut_ptr(), 3, false),
    ] {
        let info = if null_info {
            Out::null()
        } else {
            Out::from(&mut event)
        };
        // SAFETY: `data` is null or `buffer`, whose three bytes cover every
        // capacity passed.
        let code =
            unsafe { acacia_audio_midi_file_event(handle, track, index, data, capacity, info) };
        assert_eq!(code, -1);
        assert_eq!(buffer, [0xa5; 3]);
        assert_eq!(event.tick, 99);
    }
    let mut app = app();
    enter_world(&mut app.world, |_| {
        for (kind, time) in [(2, 0), (0, u64::MAX)] {
            let (code, id) = kept(99, |out| {
                acacia_audio_midi_file_playback_create(timeline.0, kind, time, out)
            });
            assert_eq!((code, id), (StatusCode::InvalidArgument, 99));
        }
        let player = playback(&timeline, 0, 0);
        assert_eq!(
            acacia_audio_midi_file_playback_pause(player.0, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_midi_file_playback_loop(player.0, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_midi_file_playback_peek(player.0, Out::null()),
            -1
        );
        // SAFETY: `buffer` holds three writable bytes.
        let read = unsafe {
            acacia_audio_midi_file_playback_read(player.0, buffer.as_mut_ptr(), 3, Out::null())
        };
        assert_eq!(read, -1);
        assert_eq!(status(&player).dispatched, 0);
    })
    .expect("no world is bound");
}
