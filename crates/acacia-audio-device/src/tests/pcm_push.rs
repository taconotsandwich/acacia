use crate::AudioState;
#[cfg(test)]
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioBusId, AudioError};
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings};
use acacia_audio_pcm::AudioPcmFormat;
use acacia_audio_pcm::engine::pcm_stream_voice;
use acacia_audio_pcm::push::AudioPcmStreamOptions;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn setup(capacity: usize, channels: u16) -> (AudioState, MixerEngine, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioMixerSettings {
        mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::for_channels(channels).unwrap()),
        sample_rate: 48_000,
        buffer_size: 32,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(capacity);
    (AudioState::new(tx, &config), MixerEngine::new_from_config(&config), rx)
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
    assert_eq!(stream.status().generation, 2);
    assert_eq!(stream.status().buffered_frames, 0);
    assert_eq!(stream.write_interleaved(&[0.25; 5]), 5);
    let completion = acacia_audio_pcm::engine::pcm_stream_completion(&stream);
    drop(stream);
    apply(&mut mixer, &rx);
    let mut output = [0.0; 16];
    let operations = measure_memory_operations(|| mixer.render(&mut output, 16, 1, 48_000));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(&output[..5], &[0.25; 5]);
    assert_eq!(&output[5..], &[0.0; 11]);
    assert!(completion.voice_finished());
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
            bus: AudioBusId::from_raw(999),
            ..options()
        },
        AudioPcmStreamOptions {
            volume: f32::NAN,
            ..options()
        },
        AudioPcmStreamOptions {
            fade_in: AudioFade::linear(-1.0),
            ..options()
        },
    ] {
        assert!(audio.play_pcm_stream(bad).is_err());
    }
    assert!(rx.is_empty());
    let mut stream = audio.play_pcm_stream(options()).unwrap();
    audio.stop(pcm_stream_voice(&stream), AudioFade::IMMEDIATE).unwrap();
    apply(&mut mixer, &rx);
    assert!(acacia_audio_pcm::engine::pcm_stream_completion(&stream).stopped());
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
    audio.stop(pcm_stream_voice(&stream), AudioFade::IMMEDIATE).unwrap();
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
    let config = AudioMixerSettings {
        sample_rate: 48_000,
        buffer_size: 32,
        buses: vec![acacia_audio_mixer::config::AudioBusConfig {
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
            bus: acacia_audio_core::AudioBusId::from_raw(41),
            ..options()
        })
        .unwrap();
    // An id below the count that no bus holds is no bus either.
    assert!(matches!(
        audio.play_pcm_stream(AudioPcmStreamOptions {
            bus: acacia_audio_core::AudioBusId::from_raw(1),
            ..options()
        }),
        Err(acacia_audio_core::AudioError::InvalidBus(_))
    ));
}
