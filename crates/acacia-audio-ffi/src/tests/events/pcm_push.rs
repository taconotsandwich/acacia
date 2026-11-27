use acacia_audio_device::AudioState;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::mixer::state::MixerEngine;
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

fn apply(mixer: &mut MixerEngine, rx: &crossbeam_channel::Receiver<AudioCommand>) {
    while let Ok(command) = rx.try_recv() {
        mixer.apply_command(command).unwrap();
    }
}

#[test]
fn pcm_push_ffi_roundtrip_release_and_stale_handles() {
    for channels in [1, 12, 64] {
        pcm_push_ffi_roundtrip(channels);
    }
}

fn pcm_push_ffi_roundtrip(channels: u16) {
    use crate::ffi_types::{FfiAudioPcmStreamOptions, FfiAudioPcmStreamStatus};
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;

    use crate::device::pcm_stream::{
        acacia_audio_pcm_stream_finish, acacia_audio_pcm_stream_flush,
        acacia_audio_pcm_stream_get_status, acacia_audio_pcm_stream_open,
        acacia_audio_pcm_stream_release, acacia_audio_pcm_stream_try_resize_buffer,
        acacia_audio_pcm_stream_write,
    };
    use acacia_audio_pcm::managed::ManagedSubscriptions;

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
