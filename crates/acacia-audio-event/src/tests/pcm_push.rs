use super::*;
use acacia_audio_device::AudioState;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::pcm::push::AudioPcmStreamOptions;
#[cfg(test)]
use acacia_audio_mixer::voice::fade::Fade;
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioConfig, voice::monitor::PlaybackState,
};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn setup(
    capacity: usize,
    channels: u16,
) -> (
    AudioState,
    MixerEngine,
    crossbeam_channel::Receiver<AudioCommand>,
) {
    let config = AudioConfig {
        mix_layout: Some(acacia_audio_core::SpeakerLayout::for_channels(channels).unwrap()),
        sample_rate: 48_000,
        buffer_size: 32,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(capacity);
    (
        AudioState::new(tx, &config),
        MixerEngine::new_from_config(&config),
        rx,
    )
}

fn options() -> AudioPcmStreamOptions {
    AudioPcmStreamOptions {
        channels: 1,
        latency_ms: 1,
        ..Default::default()
    }
}

fn apply(mixer: &mut MixerEngine, rx: &crossbeam_channel::Receiver<AudioCommand>) {
    while let Ok(command) = rx.try_recv() {
        mixer.apply_command(command).unwrap();
    }
}

#[test]
fn pcm_stream_backpressure_finish_and_whole_frame_contract() {
    let (mut audio, mut mixer, rx) = setup(8, 2);
    let mut stream = audio
        .play_pcm_stream(AudioPcmStreamOptions {
            channels: 2,
            ..options()
        })
        .unwrap();
    assert_eq!(
        stream.format(),
        AudioPcmFormat {
            sample_rate: 48_000,
            channels: 2
        }
    );
    assert_eq!(stream.write_interleaved(&[0.2; 99]), 48);
    assert_eq!(stream.write_interleaved(&[0.2; 2]), 0);
    assert_eq!(stream.status().writable_frames, 0);
    apply(&mut mixer, &rx);
    stream.finish();
    assert_eq!(stream.write_interleaved(&[0.2; 2]), 0);
    assert!(stream.flush().is_err());
    let mut output = [0.0; 128];
    let operations = measure_memory_operations(|| mixer.render(&mut output, 64, 2, 48_000));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(
        output[..96]
            .iter()
            .all(|value| (*value - 0.2 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5)
    );
    assert!(output[96..].iter().all(|value| *value == 0.0));
    assert!(stream.status().finished && stream.status().voice_finished);
    assert_eq!(stream.status().underrun_frames, 0);
    assert_eq!(stream.status().cursor.unwrap().consumed_frames, 48);
}

#[test]
fn pcm_stream_flush_drops_old_samples_and_drop_drains_short_final_block() {
    let (mut audio, mut mixer, rx) = setup(8, 1);
    let mut stream = audio.play_pcm_stream(options()).unwrap();
    assert_eq!(stream.write_interleaved(&[0.9; 5]), 5);
    let generation = stream.flush().unwrap();
    assert_eq!(generation, 2);
    assert_eq!(stream.status().buffered_frames, 0);
    assert_eq!(stream.write_interleaved(&[0.25; 5]), 5);
    let monitor = stream.monitor().clone();
    drop(stream);
    apply(&mut mixer, &rx);
    let mut output = [0.0; 16];
    let operations = measure_memory_operations(|| mixer.render(&mut output, 16, 1, 48_000));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(&output[..5], &[0.25; 5]);
    assert_eq!(&output[5..], &[0.0; 11]);
    assert!(monitor.read().state.is_terminal());
    assert_eq!(mixer.drain_reclaims(), 1);
}

#[test]
fn stopped_stream_cannot_write_or_restart_and_validation_does_not_queue() {
    let (mut audio, mut mixer, rx) = setup(8, 1);
    for bad in [
        AudioPcmStreamOptions {
            channels: 0,
            ..options()
        },
        AudioPcmStreamOptions {
            sample_rate: 0,
            ..options()
        },
        AudioPcmStreamOptions {
            latency_ms: u32::MAX,
            ..options()
        },
        AudioPcmStreamOptions {
            bus: BusId(999),
            ..options()
        },
        AudioPcmStreamOptions {
            volume: f32::NAN,
            ..options()
        },
        AudioPcmStreamOptions {
            fade_in: Fade::linear(-1.0),
            ..options()
        },
    ] {
        assert!(audio.play_pcm_stream(bad).is_err());
    }
    assert!(rx.is_empty());
    let mut stream = audio.play_pcm_stream(options()).unwrap();
    audio.stop(stream.voice(), Fade::NONE).unwrap();
    apply(&mut mixer, &rx);
    assert_eq!(stream.monitor().read().state, PlaybackState::Stopped);
    assert_eq!(stream.write_interleaved(&[0.2; 10]), 0);
    assert!(stream.flush().is_err());
}

#[test]
fn a_full_command_queue_does_not_leave_a_phantom_pcm_voice() {
    let (mut audio, mut mixer, rx) = setup(1, 1);
    audio.set_master_volume(0.5).unwrap();
    assert!(matches!(
        audio.play_pcm_stream(options()),
        Err(AudioError::CommandQueueFull)
    ));
    apply(&mut mixer, &rx);
    assert!(mixer.active_voices.is_empty());
    let mut stream = audio.play_pcm_stream(options()).unwrap();
    stream.finish();
    apply(&mut mixer, &rx);
    let mut output = [0.0; 8];
    mixer.render(&mut output, 8, 1, 48_000);
    assert!(stream.status().voice_finished);
    assert!(mixer.active_voices.is_empty());
}

#[cfg(feature = "ffi")]
#[test]
fn pcm_push_ffi_roundtrip_release_and_stale_handles() {
    for channels in [1, 12, 64] {
        pcm_push_ffi_roundtrip(channels);
    }
}

#[cfg(feature = "ffi")]
fn pcm_push_ffi_roundtrip(channels: u16) {
    use acacia_scripting_core::abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    use acacia_scripting_core::{FfiAudioPcmStreamOptions, FfiAudioPcmStreamStatus, StatusCode};

    use acacia_audio_device::ffi::pcm_stream::{
        acacia_audio_pcm_stream_finish, acacia_audio_pcm_stream_flush,
        acacia_audio_pcm_stream_get_status, acacia_audio_pcm_stream_open,
        acacia_audio_pcm_stream_release, acacia_audio_pcm_stream_try_resize_buffer,
        acacia_audio_pcm_stream_write,
    };
    use acacia_audio_device::pcm::ManagedSubscriptions;

    fn write(handle: u64, samples: &[f32], written: &mut u32) -> StatusCode {
        // SAFETY: `samples` holds `samples.len()` readable floats.
        unsafe {
            acacia_audio_pcm_stream_write(
                handle,
                samples.as_ptr(),
                samples.len() as i32,
                Out::from(written),
            )
        }
    }

    let (audio, mut mixer, rx) = setup(8, channels);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(audio);
    world.insert_resource(ManagedSubscriptions::default());
    let first = vec![0.9; 16 * usize::from(channels)];
    let mut frame = vec![0.3; usize::from(channels)];
    frame[usize::from(channels) - 1] = 0.7;
    let samples = frame.repeat(16);
    let options = FfiAudioPcmStreamOptions {
        sample_rate: 48_000,
        latency_ms: 1,
        bus: 0,
        volume: 1.0,
        fade_in_seconds: 0.0,
        channels,
        priority: 128,
        fade_shape: 0,
    };
    let handle = enter_world(&mut world, |_| {
        let (mut handle, mut voice) = (0, u32::MAX);
        // SAFETY: no concurrency options are passed, so no group is read.
        let opened = unsafe {
            acacia_audio_pcm_stream_open(
                Some(&options),
                None,
                None,
                Out::from(&mut handle),
                Out::from(&mut voice),
            )
        };
        assert_eq!(opened, StatusCode::Ok);
        assert_ne!(handle, 0);
        apply(&mut mixer, &rx);
        let mut written = 0;
        assert_eq!(write(handle, &first, &mut written), StatusCode::Ok);
        assert_eq!(written, 16);
        let mut resized = 9;
        assert_eq!(
            acacia_audio_pcm_stream_try_resize_buffer(handle, 8, Out::from(&mut resized)),
            StatusCode::Ok
        );
        assert_eq!(resized, 0);
        assert_eq!(
            acacia_audio_pcm_stream_try_resize_buffer(handle, 96, Out::from(&mut resized)),
            StatusCode::Ok
        );
        assert_eq!(resized, 1);
        assert_eq!(
            acacia_audio_pcm_stream_try_resize_buffer(handle, 0, Out::from(&mut resized)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_pcm_stream_try_resize_buffer(handle, 96, Out::null()),
            StatusCode::InvalidArgument
        );
        let mut generation = 0;
        assert_eq!(
            acacia_audio_pcm_stream_flush(handle, Out::from(&mut generation)),
            StatusCode::Ok
        );
        assert_eq!(generation, 2);
        assert_eq!(write(handle, &samples, &mut written), StatusCode::Ok);
        let mut status = FfiAudioPcmStreamStatus {
            capacity_frames: 0,
            buffered_frames: 0,
            writable_frames: 0,
            underrun_frames: 0,
            generation: 0,
            cursor_generation: 0,
            consumed_frames: 0,
            sample_rate: 0,
            channels: 0,
            flags: 0,
        };
        assert_eq!(
            acacia_audio_pcm_stream_get_status(handle, Out::from(&mut status)),
            StatusCode::Ok
        );
        assert_eq!(
            (status.buffered_frames, status.sample_rate, status.channels),
            (16, 48_000, channels)
        );
        assert_eq!(acacia_audio_pcm_stream_release(handle), StatusCode::Ok);
        assert_eq!(
            acacia_audio_pcm_stream_try_resize_buffer(handle, 96, Out::from(&mut resized)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            write(handle, &[], &mut written),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_pcm_stream_release(handle),
            StatusCode::InvalidArgument
        );
        handle
    })
    .expect("no world is bound");
    let mut output = vec![0.0; 32 * usize::from(channels)];
    let memory =
        measure_memory_operations(|| mixer.render(&mut output, 32, usize::from(channels), 48_000));
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert_eq!(&output[..samples.len()], samples);
    assert!(output[samples.len()..].iter().all(|sample| *sample == 0.0));
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_audio_pcm_stream_finish(handle),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn pcm_memory_rejection_does_not_queue_a_voice_and_reclamation_keeps_live_owners_charged() {
    let (mut audio, mut mixer, rx) = setup(1, 1);
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let bytes = 48 * 2 * std::mem::size_of::<f32>() as u64;
    let streams = Some(acacia_audio_core::AudioMemoryCategory::Streams);
    memory.set_limit(streams, bytes - 1).unwrap();
    assert!(matches!(
        audio.play_pcm_stream(options()),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(rx.is_empty());
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    memory.set_limit(streams, bytes).unwrap();
    audio.set_master_volume(1.0).unwrap();
    assert!(matches!(
        audio.play_pcm_stream(options()),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    apply(&mut mixer, &rx);
    let stream = audio.play_pcm_stream(options()).unwrap();
    assert!(
        memory
            .usage(Some(acacia_audio_core::AudioMemoryCategory::Dsp))
            .reserved_bytes
            > 0
    );
    assert_eq!(
        memory
            .usage(Some(acacia_audio_core::AudioMemoryCategory::Streams))
            .reserved_bytes,
        bytes
    );
    apply(&mut mixer, &rx);
    audio.stop(stream.voice(), Fade::NONE).unwrap();
    apply(&mut mixer, &rx);
    mixer.drain_reclaims();
    assert!(memory.usage(None).reserved_bytes > bytes);
    audio.reconcile_voices();
    drop(audio);
    let monitor_bytes = memory
        .usage(Some(acacia_audio_core::AudioMemoryCategory::Dsp))
        .reserved_bytes;
    assert!(monitor_bytes > 0);
    assert_eq!(memory.usage(None).reserved_bytes, bytes + monitor_bytes);
    drop(stream);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn pcm_stream_goes_by_bus_id_not_by_how_many_buses_stand() {
    let config = AudioConfig {
        sample_rate: 48_000,
        buffer_size: 32,
        buses: vec![acacia_audio_mixer::config::BusConfig {
            name: "Far".into(),
            id: Some(41),
            ..Default::default()
        }],
        ..Default::default()
    };
    let (tx, _rx) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(tx, &config);
    audio
        .play_pcm_stream(AudioPcmStreamOptions {
            bus: acacia_audio_core::BusId(41),
            ..options()
        })
        .unwrap();
    // An id below the count that no bus holds is no bus either.
    assert!(matches!(
        audio.play_pcm_stream(AudioPcmStreamOptions {
            bus: acacia_audio_core::BusId(1),
            ..options()
        }),
        Err(acacia_audio_core::AudioError::InvalidBus(_))
    ));
}
