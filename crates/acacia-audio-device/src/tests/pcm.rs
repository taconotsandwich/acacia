use super::*;
use crate::mixer::RenderLimits;
use crate::{AudioCommand, AudioConfig, AudioMixer, AudioState, Fade, VoiceSource, VoiceStart};
use acacia_audio_core::{BusId, VoiceId};
use acacia_audio_mixer::mixer::analysis::AudioAnalyzer;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn pair(capacity: u32) -> (Tap, AudioPcmSubscription) {
    let clock = Arc::new(DspClock::new(1000));
    subscribe(
        AudioPcmFormat {
            sample_rate: 1000,
            channels: 2,
        },
        clock,
        AudioPcmOptions {
            capacity_frames: capacity,
        },
        None,
    )
    .unwrap()
}

fn controls(capacity: usize) -> (AudioMixer, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioConfig {
        sample_rate: 1000,
        buffer_size: 4,
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(capacity);
    let audio = AudioState::new(sender, &config);
    (AudioMixer::new(&audio, &config).unwrap(), receiver)
}

#[test]
fn partial_reads_preserve_pcm_and_exact_dsp_time() {
    let (mut tap, mut reader) = pair(8);
    tap.analyze(&[1.0, -1.0, 2.0, -2.0, 3.0, -3.0], 2, 1000, 500);
    let mut output = [0.0; 4];
    let first = reader.read(&mut output).unwrap();
    assert_eq!(output, [1.0, -1.0, 2.0, -2.0]);
    assert_eq!(
        (first.frames, first.source_frame, first.dsp_sample),
        (2, 0, 500)
    );
    assert_eq!(first.host_time_nanos, 500_000_000);
    assert_eq!(first.timestamp_source, AudioTimestampSource::Dsp);
    assert_eq!(reader.status().available_frames, 1);
    let second = reader.read(&mut output).unwrap();
    assert_eq!(
        (second.frames, second.source_frame, second.dsp_sample),
        (1, 2, 502)
    );
    assert_eq!(second.host_time_nanos, 502_000_000);
    assert_eq!(output[..2], [3.0, -3.0]);
    assert!(!second.discontinuous);
}

#[test]
fn overflow_and_clock_discontinuities_are_reported_once() {
    let (mut tap, mut reader) = pair(2);
    tap.analyze(&[1.0; 8], 2, 1000, 100);
    assert_eq!(reader.status().dropped_frames, 2);
    assert_eq!(reader.read(&mut [0.0; 8]).unwrap().frames, 2);
    tap.analyze(&[2.0; 4], 2, 1000, 104);
    let gap = reader.read(&mut [0.0; 2]).unwrap();
    assert_eq!(
        (gap.source_frame, gap.dsp_sample, gap.dropped_frames),
        (4, 104, 2)
    );
    assert!(gap.discontinuous);
    let rest = reader.read(&mut [0.0; 2]).unwrap();
    assert!(!rest.discontinuous);
    assert_eq!(rest.dropped_frames, 0);
    tap.analyze(&[3.0; 4], 2, 1000, 1000);
    let jump = reader.read(&mut [0.0; 4]).unwrap();
    assert!(jump.discontinuous);
    assert_eq!(jump.dropped_frames, 0);
    tap.reset();
    tap.analyze(&[4.0; 4], 2, 1000, 1002);
    assert!(reader.read(&mut [0.0; 2]).unwrap().discontinuous);
    assert!(!reader.read(&mut [0.0; 2]).unwrap().discontinuous);
}

#[test]
fn invalid_reads_leave_pcm_queued_and_stopped_readers_can_drain() {
    let (mut tap, mut reader) = pair(8);
    tap.analyze(&[0.5; 8], 2, 1000, 0);
    assert!(reader.read(&mut [0.0; 3]).is_err());
    assert_eq!(reader.read(&mut []).unwrap().frames, 0);
    assert_eq!(reader.status().available_frames, 4);
    reader.stop();
    tap.analyze(&[1.0; 8], 2, 1000, 4);
    assert!(reader.status().finished);
    let mut out = [0.0; 8];
    assert_eq!(reader.read(&mut out).unwrap().frames, 4);
    assert_eq!(out, [0.5; 8]);
    assert_eq!(reader.read(&mut out).unwrap().frames, 0);
}

#[test]
fn format_change_or_source_destruction_finishes_without_reinterpreting_queued_frames() {
    for rate in [1000, 2000] {
        let (mut tap, mut reader) = pair(8);
        tap.analyze(&[0.25; 8], 2, 1000, 0);
        if rate == 1000 {
            drop(tap);
        } else {
            tap.analyze(&[1.0; 8], 2, rate, 4);
        }
        assert!(reader.status().finished);
        assert_eq!(
            reader.format(),
            AudioPcmFormat {
                sample_rate: 1000,
                channels: 2
            }
        );
        assert_eq!(reader.read(&mut [0.0; 8]).unwrap().frames, 4);
        assert_eq!(reader.read(&mut [0.0; 8]).unwrap().frames, 0);
    }
}

#[test]
fn bus_subscribers_observe_post_fader_pcm_independently_without_callback_allocations() {
    let (mut mixer, receiver) = controls(16);
    let mut first = mixer
        .subscribe_pcm(BusId(0), AudioPcmOptions { capacity_frames: 4 })
        .unwrap();
    let mut second = mixer
        .subscribe_pcm(
            BusId(0),
            AudioPcmOptions {
                capacity_frames: 16,
            },
        )
        .unwrap();
    let config = AudioConfig {
        sample_rate: 1000,
        buffer_size: 4,
        ..Default::default()
    };
    let mut engine = MixerEngine::new_from_config(&config);
    engine
        .prepare_render(RenderLimits::new(4, 2), 1000)
        .unwrap();
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(1),
            source: VoiceSource::Buffer,
            clip_data: Arc::from([1.0; 32]),
            clip_sample_rate: 1000,
            clip_channels: 2,
            start: VoiceStart::default(),
        })
        .unwrap();
    engine
        .apply_command(AudioCommand::SetBusVolume {
            bus: BusId(0),
            volume: 0.25,
            fade: Fade::NONE,
        })
        .unwrap();
    let install_first = receiver.try_recv().unwrap();
    let install_second = receiver.try_recv().unwrap();
    let mut out = [0.0; 8];
    let operations = measure_memory_operations(|| {
        engine.apply_command(install_first).unwrap();
        engine.apply_command(install_second).unwrap();
        engine.render(&mut out, 4, 2, 1000);
        engine.advance_clock(4);
        engine.render(&mut out, 4, 2, 1000);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(first.status().dropped_frames, 4);
    assert_eq!(second.status().dropped_frames, 0);
    assert_eq!(first.read(&mut out).unwrap().dsp_sample, 0);
    assert_eq!(out, [0.25 * std::f32::consts::FRAC_1_SQRT_2; 8]);
    assert_eq!(second.status().available_frames, 8);
    assert_eq!(second.read(&mut out).unwrap().dsp_sample, 0);
    assert_eq!(out, [0.25 * std::f32::consts::FRAC_1_SQRT_2; 8]);
    assert_eq!(second.read(&mut out).unwrap().dsp_sample, 4);
    drop(first);
    mixer.reap_pcm();
    let remove = receiver.try_recv().unwrap();
    let operations = measure_memory_operations(|| engine.apply_command(remove).unwrap());
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(engine.drain_reclaims(), 1);
    engine.advance_clock(4);
    engine.render(&mut out, 4, 2, 1000);
    assert_eq!(second.read(&mut out).unwrap().dsp_sample, 8);
    assert_eq!(out, [0.25 * std::f32::consts::FRAC_1_SQRT_2; 8]);
}

#[test]
fn invalid_subscriptions_and_full_queues_preserve_slots_and_reaping_retries() {
    let (mut mixer, receiver) = controls(1);
    for capacity_frames in [0, 1_048_577] {
        assert!(
            mixer
                .subscribe_pcm(BusId(0), AudioPcmOptions { capacity_frames })
                .is_err()
        );
    }
    assert!(
        mixer
            .subscribe_pcm(BusId(99), AudioPcmOptions::default())
            .is_err()
    );
    assert!(receiver.is_empty());
    let first = mixer
        .subscribe_pcm(BusId(0), AudioPcmOptions::default())
        .unwrap();
    assert!(matches!(
        mixer.subscribe_pcm(BusId(0), AudioPcmOptions::default()),
        Err(AudioError::CommandQueueFull)
    ));
    first.stop();
    mixer.reap_pcm();
    assert_eq!(receiver.len(), 1);
    drop(receiver.try_recv().unwrap());
    mixer.reap_pcm();
    assert!(matches!(
        receiver.try_recv().unwrap(),
        AudioCommand::SetBusAnalyzer {
            slot: 3,
            analyzer: None,
            ..
        }
    ));
    let mut subscriptions = Vec::new();
    let mut producers = Vec::new();
    for slot in 3..11 {
        subscriptions.push(
            mixer
                .subscribe_pcm(BusId(0), AudioPcmOptions::default())
                .unwrap(),
        );
        let command = receiver.try_recv().unwrap();
        assert!(
            matches!(&command, AudioCommand::SetBusAnalyzer { slot: sent, .. } if *sent == slot)
        );
        // Retain the producer so these remain live rather than finished slots.
        producers.push(command);
    }
    assert!(
        mixer
            .subscribe_pcm(BusId(0), AudioPcmOptions::default())
            .is_err()
    );
    subscriptions[3].stop();
    let _replacement = mixer
        .subscribe_pcm(BusId(0), AudioPcmOptions::default())
        .unwrap();
    assert!(matches!(
        receiver.try_recv().unwrap(),
        AudioCommand::SetBusAnalyzer { slot: 6, .. }
    ));
}
