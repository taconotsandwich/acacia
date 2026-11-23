use super::*;
use acacia_audio_core::AudioClip;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig, state::options::PlayOptions};
use acacia_scripting_core::FfiAudioCommandReplayProgress;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::ptr::null_mut;

/// Progress no call writes, to tell a written one apart.
const UNWRITTEN: FfiAudioCommandReplayProgress = FfiAudioCommandReplayProgress {
    position_frames: 7,
    total_frames: 7,
    sample_rate: 7,
    channels: 7,
    finished: 7,
};

#[path = "ffi_command_results.rs"]
mod results;

#[path = "ffi_command_memory.rs"]
mod memory;

fn options() -> FfiAudioCommandCaptureOptions {
    FfiAudioCommandCaptureOptions {
        max_checkpoint_bytes: 1024 * 1024,
        max_input_bytes: 1024 * 1024,
        max_commands: 16,
        max_payload_bytes: 1024 * 1024,
        max_render_blocks: 16,
    }
}

fn read_log(log: u64) -> Vec<u8> {
    let mut length = 0;
    assert_eq!(
        acacia_audio_command_log_size(log, Out::from(&mut length)),
        StatusCode::Ok
    );
    let mut bytes = Vec::new();
    while bytes.len() < length as usize {
        let mut chunk = [0u8; 127];
        let mut read = u32::MAX;
        // SAFETY: `chunk` holds 127 writable bytes.
        let status = unsafe {
            acacia_audio_command_log_read(
                log,
                bytes.len() as u64,
                chunk.as_mut_ptr(),
                127,
                Out::from(&mut read),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        bytes.extend_from_slice(&chunk[..read as usize]);
    }
    bytes
}

fn progress(replay: u64) -> FfiAudioCommandReplayProgress {
    let mut output = UNWRITTEN;
    assert_eq!(
        acacia_audio_command_replay_get_progress(replay, Out::from(&mut output)),
        StatusCode::Ok
    );
    output
}

#[test]
fn command_capture_ffi_replays_saved_logs_after_world_and_handles_are_released() {
    let config = AudioConfig {
        physical_voices: 1,
        virtual_voices: 1,
        buffer_size: 64,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(32);
    let mut audio = AudioState::new(tx, &config);
    audio.clock_handle().advance(u64::MAX - 1024);
    let mut mixer = MixerEngine::new_from_config(&config);
    mixer.clock = audio.clock_handle();
    let clip = AudioClip::buffered(vec![0.25; 256].into(), 48000, 1, 256, 256.0 / 48000.0);
    audio.play(&clip, &PlayOptions::default()).unwrap();
    for command in rx.try_iter() {
        mixer.apply_command(command).unwrap();
    }
    let mut world = acacia_ecs::World::new();
    world.insert_resource(audio);
    let mut memory = 0;
    assert_eq!(
        crate::ffi::memory::acacia_audio_memory_create(Out::from(&mut memory)),
        StatusCode::Ok
    );
    let mut expected = Vec::new();
    let (bytes, decoded) = enter_world(&mut world, |scope| {
        let mut capture = 0;
        assert_eq!(
            acacia_audio_command_capture_start(Some(&options()), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_command_capture_start(Some(&options()), Out::from(&mut capture)),
            StatusCode::Ok
        );
        let mut duplicate = 0;
        assert_eq!(
            acacia_audio_command_capture_start(Some(&options()), Out::from(&mut duplicate)),
            StatusCode::InvalidArgument
        );
        assert_eq!(duplicate, 0);
        let mut pending = 0;
        assert_eq!(
            acacia_audio_command_capture_snapshot(capture, Out::from(&mut pending)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_command_replay_create(memory, pending, Out::from(&mut duplicate)),
            StatusCode::InvalidArgument
        );
        let pending_bytes = read_log(pending);
        for (frames, volume) in [(7, 0.75), (5, 0.25)] {
            scope.with_mut(|world| {
                world
                    .get_resource::<AudioState>()
                    .unwrap()
                    .try_send(AudioCommand::SetMasterVolume { volume })
                    .unwrap();
            });
            for command in rx.try_iter() {
                mixer.apply_command(command).unwrap();
            }
            let mut samples = vec![0.0; frames * 2];
            mixer.render(&mut samples, frames, 2, 48000);
            mixer.clock.advance(frames as u64);
            mixer.drain_reclaims();
            expected.extend(samples);
        }
        assert_eq!(acacia_audio_command_capture_stop(capture), StatusCode::Ok);
        let mut log = 0;
        assert_eq!(
            acacia_audio_command_capture_snapshot(capture, Out::from(&mut log)),
            StatusCode::Ok
        );
        let bytes = read_log(log);
        assert_eq!(read_log(pending), pending_bytes);
        let decoded: crate::AudioCommandCaptureLog = serde_json::from_slice(&bytes).unwrap();
        assert!(!decoded.status.recording);
        assert_eq!(decoded.status.dispatched, 2);
        assert_eq!(decoded.start_dsp_sample, u64::MAX - 1024);
        assert_eq!(
            acacia_audio_command_capture_release(capture),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_command_capture_stop(capture),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_command_log_release(log), StatusCode::Ok);
        assert_eq!(acacia_audio_command_log_release(pending), StatusCode::Ok);
        (bytes, decoded)
    })
    .expect("no world is bound");
    drop(world);
    drop(mixer);
    let mut imported = 0;
    // SAFETY: `bytes` is readable for its length.
    let status = unsafe {
        acacia_audio_command_log_import(
            memory,
            bytes.as_ptr(),
            bytes.len() as u64,
            Out::from(&mut imported),
        )
    };
    assert_eq!(status, StatusCode::Ok);
    let mut replay = 0;
    let mut rejected = 99;
    assert_eq!(
        acacia_audio_command_replay_create(0, imported, Out::from(&mut rejected)),
        StatusCode::InvalidArgument
    );
    assert_eq!(rejected, 99);
    assert_eq!(
        crate::ffi::memory::acacia_audio_set_memory_limit(memory, 1, 0),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_audio_command_replay_create(memory, imported, Out::from(&mut rejected)),
        StatusCode::PoolFull
    );
    assert_eq!(rejected, 99);
    assert_eq!(
        crate::ffi::memory::acacia_audio_set_memory_limit(memory, 1, u64::MAX),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_audio_command_replay_create(memory, imported, Out::from(&mut replay)),
        StatusCode::Ok
    );
    assert_eq!(
        crate::ffi::memory::acacia_audio_memory_release(memory),
        StatusCode::Ok
    );
    assert_eq!(acacia_audio_command_log_release(imported), StatusCode::Ok);
    let mut samples = [9.0; 5];
    let mut frames = 99;
    // SAFETY: `samples` holds 5 writable floats.
    let status =
        unsafe { acacia_audio_command_replay_render(replay, samples.as_mut_ptr(), 4, Out::null()) };
    assert_eq!(status, StatusCode::InvalidArgument);
    // SAFETY: `samples` holds 5 writable floats.
    let status = unsafe {
        acacia_audio_command_replay_render(replay, samples.as_mut_ptr(), 5, Out::from(&mut frames))
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(frames, 99);
    assert_eq!(samples, [9.0; 5]);
    assert_eq!(progress(replay).position_frames, 0);
    let rendered = std::thread::spawn(move || {
        let initial = progress(replay);
        assert_eq!(
            (initial.total_frames, initial.channels, initial.sample_rate),
            (12, 2, 48000)
        );
        let mut rendered = Vec::new();
        while progress(replay).finished == 0 {
            let mut output = [99.0; 10];
            let mut frames = 0;
            // SAFETY: `output` holds 10 writable floats.
            let status = unsafe {
                acacia_audio_command_replay_render(
                    replay,
                    output.as_mut_ptr(),
                    10,
                    Out::from(&mut frames),
                )
            };
            assert_eq!(status, StatusCode::Ok);
            rendered.extend_from_slice(&output[..frames as usize * 2]);
            assert!(
                output[frames as usize * 2..]
                    .iter()
                    .all(|value| *value == 0.0)
            );
        }
        assert_eq!(progress(replay).position_frames, 12);
        assert_eq!(acacia_audio_command_replay_release(replay), StatusCode::Ok);
        assert_eq!(
            acacia_audio_command_replay_release(replay),
            StatusCode::InvalidArgument
        );
        rendered
    })
    .join()
    .unwrap();
    assert_eq!(rendered, expected);
    assert!(rendered.iter().any(|value| *value != 0.0));
    if let Some(path) = std::env::var_os("ACACIA_UPDATE_COMMAND_REPLAY_FIXTURE") {
        let fixture = serde_json::json!({"log": decoded, "samples": expected});
        std::fs::write(path, serde_json::to_vec(&fixture).unwrap()).unwrap();
    }
}

#[test]
fn command_capture_ffi_rejects_bad_pointers_offsets_and_wrong_handle_kinds() {
    let mut handle = 91;
    // SAFETY: the literal is readable for its 2 bytes.
    let status =
        unsafe { acacia_audio_command_log_import(0, b"{}".as_ptr(), 2, Out::from(&mut handle)) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(handle, 91);
    // SAFETY: a null `data` is refused before it is read.
    let status =
        unsafe { acacia_audio_command_log_import(0, std::ptr::null(), 3, Out::from(&mut handle)) };
    assert_eq!(status, StatusCode::InvalidArgument);
    let memory = acacia_audio_core::AudioMemory::default();
    let bytes =
        acacia_audio_mixer::command_capture::json::JsonStorage::copy_from(&[1, 2, 3], &memory)
            .unwrap();
    let storage =
        entry_storage::<acacia_audio_mixer::command_capture::json::JsonStorage>(&memory).unwrap();
    let log = insert(&logs::LOGS, bytes, storage);
    let mut output = [9; 4];
    let mut read = 99;
    // SAFETY: `output` holds 4 writable bytes.
    let status = unsafe {
        acacia_audio_command_log_read(log, 4, output.as_mut_ptr(), 4, Out::from(&mut read))
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(output, [9; 4]);
    assert_eq!(read, 99);
    // SAFETY: `output` holds 4 writable bytes.
    let status =
        unsafe { acacia_audio_command_log_read(log, 0, output.as_mut_ptr(), 4, Out::null()) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(output, [9; 4]);
    // SAFETY: a zero capacity never touches the null `out`.
    let status =
        unsafe { acacia_audio_command_log_read(log, 3, null_mut(), 0, Out::from(&mut read)) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(read, 0);
    assert_eq!(
        acacia_audio_command_capture_release(log),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_audio_command_replay_release(log),
        StatusCode::InvalidArgument
    );
    assert_eq!(read_log(log), [1, 2, 3]);
    assert_eq!(acacia_audio_command_log_release(log), StatusCode::Ok);
}

#[test]
fn command_capture_release_stops_recording_while_a_snapshot_reader_retains_ownership() {
    let (tx, _rx) = crossbeam_channel::bounded(8);
    let audio = AudioState::new(tx, &AudioConfig::default());
    let capture = audio.capture_commands(Default::default()).unwrap();
    let storage = entry_storage::<AudioCommandCapture>(&audio.memory()).unwrap();
    let handle = insert(&CAPTURES, capture, storage);
    let reader = get(&CAPTURES, handle).unwrap();
    assert!(reader.snapshot().status.recording);
    assert_eq!(acacia_audio_command_capture_release(handle), StatusCode::Ok);
    assert!(!reader.snapshot().status.recording);
    let next = audio.capture_commands(Default::default()).unwrap();
    drop(reader);
    assert!(next.snapshot().status.recording);
}
