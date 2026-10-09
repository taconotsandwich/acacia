//! One-shot playback: the `acacia_audio_play*` entry points and the clip
//! resolution behind them.

use std::sync::Arc;

#[cfg(feature = "wav")]
use acacia_audio::AudioCodec;
use acacia_audio::ffi::{acacia_audio_play, acacia_audio_play_at, acacia_audio_play_at_2d};
use acacia_audio::{AudioClip, AudioClipData, AudioClipLoadType, AudioCommand, AudioState};
use acacia_core::AssetId;
use acacia_loader::handle::{Handle, UntypedHandle};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::assets::alloc_asset_handle;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiVec2, FfiVec3, StatusCode};
use glam::Vec3;

use super::support::{
    audio_world, audio_world_with_queue_capacity, make_audio_handle, play, written,
};
#[cfg(feature = "wav")]
use super::support::{generate_pcm16_wav_bytes, make_streaming_audio_handle};

#[test]
fn play_returns_voice_id_and_command_uses_clip_data() {
    let (mut world, rx) = audio_world();
    enter_world(&mut world, |_| {
        let handle = make_audio_handle();
        let voice_id = play(handle, None).unwrap();
        assert_eq!(
            acacia_audio::ffi::acacia_audio_voice_get_state(voice_id),
            1,
            "a queued managed voice stays controllable before rendering"
        );
        assert_eq!(
            acacia_audio::ffi::acacia_audio_voice_get_position(voice_id),
            0.0
        );
        let command = rx.try_recv().unwrap();
        match command {
            AudioCommand::PlayVoice {
                clip_data,
                clip_sample_rate,
                clip_channels,
                ..
            } => {
                assert_eq!(clip_data.len(), 4);
                assert_eq!(clip_sample_rate, 48_000);
                assert_eq!(clip_channels, 2);
            }
            other => panic!("expected PlayVoice, got {other:?}"),
        }
    })
    .expect("no world is bound");
}

#[test]
fn play_null_out_returns_invalid() {
    let (mut world, _rx) = audio_world();
    enter_world(&mut world, |_| {
        let handle = make_audio_handle();
        // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
        let status = unsafe {
            acacia_audio_play(
                handle,
                None,
                std::ptr::null(),
                0,
                None,
                std::ptr::null(),
                0,
                None,
                None,
                None,
                std::ptr::null(),
                0,
                Out::null(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_voice_id: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn play_invalid_handle_returns_invalid() {
    let (mut world, _rx) = audio_world();
    enter_world(&mut world, |_| {
        assert_eq!(play(0, None), Err(StatusCode::InvalidArgument));
    })
    .expect("no world is bound");
}

#[test]
fn play_full_command_queue_returns_pool_full_and_sets_error() {
    let (mut world, _rx) = audio_world_with_queue_capacity(1);
    world
        .resource::<AudioState>()
        .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
        .unwrap();
    enter_world(&mut world, |_| {
        let handle = make_audio_handle();
        assert_eq!(play(handle, None), Err(StatusCode::PoolFull));
        assert_eq!(peek_last_error(), "audio command queue full");
    })
    .expect("no world is bound");
}

#[test]
fn play_rejects_clip_with_mismatched_load_type() {
    let (mut world, _rx) = audio_world();
    enter_world(&mut world, |_| {
        let handle = Handle::<AudioClip>::new(AssetId::new());
        handle.set_loading();
        assert!(handle.set_loaded(AudioClip {
            metadata: Default::default(),
            load_type: AudioClipLoadType::Streaming,
            data: AudioClipData::Buffer(Arc::from([0.0f32, 0.0].as_slice())),
            sample_rate: 48_000,
            channels: 1,
            frames: 2,
            duration: 2.0 / 48_000.0,
        }));
        let raw = alloc_asset_handle(UntypedHandle::from_typed(&handle));
        assert_eq!(play(raw, None), Err(StatusCode::InvalidArgument));
    })
    .expect("no world is bound");
}

// The two streaming tests feed the decoder WAV bytes. `wav` is an opt-in
// feature of acacia-audio that this target does not require, and without it
// the FFI arm reports the missing decoder instead of starting a stream.
#[cfg(feature = "wav")]
#[test]
fn play_streaming_clip_decodes_and_uses_streaming_source() {
    let (mut world, rx) = audio_world();
    enter_world(&mut world, |_| {
        let path = std::env::temp_dir().join(format!("acacia-streaming-{}.wav", AssetId::new()));
        std::fs::write(&path, generate_pcm16_wav_bytes(48_000, 2, 4)).unwrap();
        let handle = make_streaming_audio_handle(path.clone());
        if !cfg!(feature = "wav") {
            let mut voice_id = 0u32;
            // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
            let status = unsafe {
                acacia_audio_play(
                    handle,
                    None,
                    std::ptr::null(),
                    0,
                    None,
                    std::ptr::null(),
                    0,
                    None,
                    None,
                    None,
                    std::ptr::null(),
                    0,
                    Out::from(&mut voice_id),
                )
            };
            assert_eq!(status, StatusCode::InvalidArgument);
            assert!(peek_last_error().contains("Wav decoder is disabled"));
            assert_eq!(voice_id, 0);
            assert!(rx.is_empty());
            std::fs::remove_file(path).unwrap();
            return;
        }
        assert!(play(handle, None).is_ok());
        let command = rx.try_recv().unwrap();
        match command {
            AudioCommand::PlayStream { stream, .. } => {
                let stream = stream.monitor();
                wait_for_stream(&stream, 4);
                assert_eq!(stream.sample_rate(), 48_000);
                assert_eq!(stream.channels(), 2);
            }
            other => panic!("expected PlayStream, got {other:?}"),
        }
        let _ = std::fs::remove_file(path);
    })
    .expect("no world is bound");
}

#[cfg(feature = "wav")]
#[test]
fn play_streaming_clip_can_decode_imported_encoded_bytes_without_source_file() {
    let (mut world, rx) = audio_world();
    enter_world(&mut world, |_| {
        let handle = Handle::<AudioClip>::new(AssetId::new());
        handle.set_loading();
        assert!(handle.set_loaded(AudioClip::streaming_encoded(
            std::path::PathBuf::from("missing-source.wav"),
            AudioCodec::Wav,
            Arc::from(generate_pcm16_wav_bytes(48_000, 2, 4).into_boxed_slice()),
            48_000,
            2,
            4,
            4.0 / 48_000.0,
        )));
        let raw = alloc_asset_handle(UntypedHandle::from_typed(&handle));
        if !cfg!(feature = "wav") {
            let mut voice_id = 0u32;
            // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
            let status = unsafe {
                acacia_audio_play(
                    raw,
                    None,
                    std::ptr::null(),
                    0,
                    None,
                    std::ptr::null(),
                    0,
                    None,
                    None,
                    None,
                    std::ptr::null(),
                    0,
                    Out::from(&mut voice_id),
                )
            };
            assert_eq!(status, StatusCode::InvalidArgument);
            assert!(peek_last_error().contains("Wav decoder is disabled"));
            assert_eq!(voice_id, 0);
            assert!(rx.is_empty());
            return;
        }
        assert!(play(raw, None).is_ok());
        let command = rx.try_recv().unwrap();
        match command {
            AudioCommand::PlayStream { stream, .. } => wait_for_stream(&stream.monitor(), 4),
            other => panic!("expected PlayStream, got {other:?}"),
        }
    })
    .expect("no world is bound");
}

#[test]
fn play_at_sends_spatial_command() {
    let (mut world, rx) = audio_world();
    enter_world(&mut world, |_| {
        let handle = make_audio_handle();
        let pos = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let status = written(|out| {
            // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
            unsafe {
                acacia_audio_play_at(
                    handle,
                    pos,
                    None,
                    std::ptr::null(),
                    0,
                    None,
                    std::ptr::null(),
                    0,
                    None,
                    None,
                    None,
                    std::ptr::null(),
                    0,
                    out,
                )
            }
        });
        assert!(status.is_ok());
        let command = rx.try_recv().unwrap();
        match command {
            AudioCommand::PlayVoice { start, .. } => {
                let spatial = start
                    .spatial
                    .expect("spatial playback should carry a position");
                assert_eq!(spatial.position, Vec3::new(1.0, 2.0, 3.0));
            }
            other => panic!("expected spatial PlayVoice, got {other:?}"),
        }
    })
    .expect("no world is bound");
}

#[test]
fn play_at_2d_sends_spatial_command_on_xy_plane() {
    let (mut world, rx) = audio_world();
    enter_world(&mut world, |_| {
        let handle = make_audio_handle();
        let pos = FfiVec2 { x: -4.0, y: 5.5 };
        let status = written(|out| {
            // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
            unsafe {
                acacia_audio_play_at_2d(
                    handle,
                    pos,
                    None,
                    std::ptr::null(),
                    0,
                    None,
                    std::ptr::null(),
                    0,
                    None,
                    None,
                    None,
                    std::ptr::null(),
                    0,
                    out,
                )
            }
        });
        assert!(status.is_ok());
        let command = rx.try_recv().unwrap();
        match command {
            AudioCommand::PlayVoice { start, .. } => {
                let spatial = start
                    .spatial
                    .expect("spatial playback should carry a position");
                assert_eq!(spatial.position, Vec3::new(-4.0, 5.5, 0.0));
            }
            other => panic!("expected 2D spatial PlayVoice, got {other:?}"),
        }
    })
    .expect("no world is bound");
}

#[cfg(feature = "wav")]
fn wait_for_stream(stream: &acacia_audio::StreamingVoiceMonitor, frames: usize) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while stream.buffered_frames() < frames && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(stream.buffered_frames(), frames);
}
