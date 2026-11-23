use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::command::VoiceStart;
use acacia_audio_mixer::state::RuntimeAudioCommand;
use acacia_audio_mixer::voice::monitor::PlaybackState;
use acacia_audio_mixer::voice::monitor::VoiceMonitor;
use acacia_audio_mixer::voice::source::VoiceSource;
use std::ptr::NonNull;

use objc2_core_audio_types::{AudioBuffer, AudioBufferList};

use super::*;
use crate::output::phase::PlanarBuffer;

fn mono(samples: &mut [f32]) -> AudioBufferList {
    AudioBufferList {
        mNumberBuffers: 1,
        mBuffers: [AudioBuffer {
            mNumberChannels: 1,
            mDataByteSize: std::mem::size_of_val(samples) as u32,
            mData: samples.as_mut_ptr().cast(),
        }],
    }
}

#[test]
fn planar_callbacks_account_for_the_whole_quantum_without_allocating() {
    let (mut producer, consumer, sender, control, clock) = bridge();
    sender
        .try_send(RuntimeAudioCommand {
            generation: control.current_generation(),
            command: AudioCommand::PlayVoice {
                voice_id: VoiceId(1),
                source: VoiceSource::Buffer,
                clip_data: (0..16_000).map(|frame| frame as f32 / 16_000.0).collect(),
                clip_sample_rate: 48_000,
                clip_channels: 1,
                start: VoiceStart::default(),
            },
        })
        .unwrap();
    let mut adapter = convert::FormatAdapter::with_layout(
        consumer.format,
        consumer.format,
        &consumer.mix_layout,
        &consumer.mix_layout,
        &consumer.memory,
    )
    .unwrap();
    let mut planar = PlanarBuffer::new(1, 256, &consumer.memory).unwrap();
    consumer.prepare_callback(&mut producer, 3079).unwrap();
    consumer.activate(
        201,
        crate::session::Session::for_clock(&clock).device_epoch(),
    );
    let mut samples = vec![0.0; 3079];
    let mut buffers = mono(&mut samples);
    for cycle in 0..4 {
        let operations = measure_memory_operations(|| {
            // SAFETY: `buffers` is a complete mono list over live sample storage.
            let rendered = unsafe {
                consumer.render_planar(
                    201,
                    &mut adapter,
                    &mut planar,
                    NonNull::from(&mut buffers),
                    3079,
                    Duration::from_millis(2),
                )
            };
            assert_eq!(rendered, Ok(0));
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        for (frame, sample) in samples.iter().enumerate() {
            assert_eq!(*sample, (cycle * 3079 + frame) as f32 / 16_000.0);
        }
        producer.pump();
        assert_eq!(clock.current_samples(), ((cycle + 1) * 3079) as u64);
        assert!(clock.output_latency_frames() >= 3 * 3079 + 96);
    }
}

#[test]
fn retired_busy_and_malformed_planar_callbacks_do_not_advance_the_clock() {
    let (mut producer, consumer, _sender, _control, clock) = bridge();
    let mut adapter = convert::FormatAdapter::new(
        consumer.format,
        consumer.format,
        &consumer.mix_layout,
        &consumer.memory,
    )
    .unwrap();
    let mut planar = PlanarBuffer::new(1, 3, &consumer.memory).unwrap();
    producer.pump();
    consumer.activate(
        202,
        crate::session::Session::for_clock(&clock).device_epoch(),
    );
    let mut samples = [5.0; 8];
    let mut buffers = mono(&mut samples);
    // SAFETY: `buffers` is a complete mono list over live sample storage.
    let rendered = unsafe {
        consumer.render_planar(
            201,
            &mut adapter,
            &mut planar,
            NonNull::from(&mut buffers),
            8,
            Duration::ZERO,
        )
    };
    assert_eq!(rendered, Ok(0));
    assert_eq!(samples, [0.0; 8]);
    let held = consumer.consumer.lock().unwrap();
    samples.fill(6.0);
    // SAFETY: `buffers` is a complete mono list over live sample storage.
    let rendered = unsafe {
        consumer.render_planar(
            202,
            &mut adapter,
            &mut planar,
            NonNull::from(&mut buffers),
            8,
            Duration::ZERO,
        )
    };
    assert_eq!(rendered, Ok(8));
    assert_eq!(samples, [0.0; 8]);
    drop(held);
    samples.fill(7.0);
    buffers.mBuffers[0].mDataByteSize = 4;
    // SAFETY: `buffers` is a complete mono list over live sample storage.
    let rendered = unsafe {
        consumer.render_planar(
            202,
            &mut adapter,
            &mut planar,
            NonNull::from(&mut buffers),
            8,
            Duration::ZERO,
        )
    };
    assert_eq!(rendered, Err(()));
    assert_eq!(samples, [7.0; 8]);
    assert_eq!(clock.current_samples(), 0);
}

#[test]
fn phase_selection_reports_system_routing_and_preserves_the_mixer_format() {
    let config = AudioConfig {
        output_backend: Some(acacia_audio_mixer::backend::AudioBackend::Phase),
        output_device: Some("phase:not-a-hal-device".into()),
        mix_layout: Some(acacia_audio_core::SpeakerLayout::surround_5_1()),
        ..Default::default()
    };
    assert!(DeviceSpec::select(&config, None).is_err());
    let config = AudioConfig {
        output_device: None,
        ..config
    };
    if !crate::output::phase::available() {
        assert!(DeviceSpec::select(&config, None).is_err());
        return;
    }
    let mixer = acacia_audio_mixer::pcm::AudioPcmFormat {
        channels: 6,
        sample_rate: 44_100,
    };
    let spec = DeviceSpec::select(&config, Some(mixer)).unwrap();
    assert_eq!(
        spec.format.backend,
        acacia_audio_mixer::backend::AudioBackend::Phase
    );
    assert_eq!(spec.format.device_id, "phase:default");
    assert_eq!((spec.format.sample_rate, spec.format.channels), (44_100, 6));
    assert_eq!(spec.current_format().unwrap(), spec.selected);
    assert_eq!(spec.selected.sample_format(), cpal::SampleFormat::F32);
    assert_eq!(spec.format.buffering, Default::default());
}

#[test]
#[cfg(target_os = "macos")]
#[ignore = "opens the Mac system output with silent PCM; run in the acceptance app bundle"]
fn phase_output_preserves_a_voice_through_manual_and_coreaudio_switches() {
    assert!(
        crate::output::phase::available(),
        "PHASE pull stream is unavailable"
    );
    use cpal::traits::{DeviceTrait, HostTrait};
    let sample_rate = cpal::default_host()
        .default_output_device()
        .unwrap()
        .default_output_config()
        .unwrap()
        .sample_rate();
    let config = AudioConfig {
        output_backend: Some(acacia_audio_mixer::backend::AudioBackend::Phase),
        sample_rate,
        buffer_size: 256,
        ..Default::default()
    };
    let diagnostics = AudioDiagnostics::default();
    let control = AudioRuntimeControl::new(Default::default());
    control.begin_generation();
    let (mut stream, resources) =
        AudioOutputStream::open(&config, diagnostics.clone(), control.clone(), None).unwrap();
    assert_eq!(
        resources.format.as_ref().unwrap().backend,
        acacia_audio_mixer::backend::AudioBackend::Phase
    );
    let monitor = VoiceMonitor::default();
    resources
        .commands
        .try_send(RuntimeAudioCommand {
            generation: control.current_generation(),
            command: AudioCommand::PlayVoice {
                voice_id: VoiceId(1),
                source: VoiceSource::Buffer,
                clip_data: vec![0.0; 88_200].into(),
                clip_sample_rate: sample_rate,
                clip_channels: 2,
                start: VoiceStart {
                    looping: true,
                    monitor: Some(monitor.clone()),
                    ..Default::default()
                },
            },
        })
        .unwrap();
    let wait = |predicate: &mut dyn FnMut() -> bool| {
        crate::workloads::wait::wait_until("PHASE acceptance timed out", None, || {
            (predicate()).then_some(())
        });
    };
    wait(&mut || monitor.played_seconds() > 0.05);
    for backend in [
        acacia_audio_mixer::backend::AudioBackend::Phase,
        acacia_audio_mixer::backend::AudioBackend::CoreAudio,
        acacia_audio_mixer::backend::AudioBackend::Phase,
    ] {
        wait(&mut || stream.enter_manual().unwrap());
        let before = resources.clock.current_samples();
        assert!(stream.consumer.manual_suspended.load(Ordering::Acquire));
        assert_eq!(resources.clock.current_samples(), before);
        let mut pcm = [1.0; 1024];
        stream.access.render_into(&mut pcm).unwrap();
        assert_eq!(pcm, [0.0; 1024]);
        assert_eq!(resources.clock.current_samples(), before + 512);
        let played = monitor.played_seconds();
        let selected = stream
            .switch_device(&AudioConfig {
                output_backend: Some(backend),
                ..config.clone()
            })
            .unwrap();
        assert_eq!(selected.backend, backend);
        wait(&mut || resources.clock.current_samples() >= before + 1024);
        assert!(!stream.consumer.has_error());
        assert_eq!(monitor.read().state, PlaybackState::Playing);
        assert!(monitor.played_seconds() >= played);
    }
    wait(&mut || stream.enter_manual().unwrap());
    let before = resources.clock.current_samples();
    let callbacks = Arc::downgrade(&stream.consumer);
    drop(stream);

    crate::workloads::wait::wait_until("PHASE callbacks outlived shutdown", None, || {
        (callbacks.upgrade().is_none()).then_some(())
    });
    assert_eq!(resources.clock.current_samples(), before);
    eprintln!(
        "PHASE actual-output acceptance: rate={sample_rate}, clock={before}, silent_pcm=true, manual=true, coreaudio_round_trip=true, stopped=true, diagnostics={:?}",
        diagnostics.snapshot()
    );
}
