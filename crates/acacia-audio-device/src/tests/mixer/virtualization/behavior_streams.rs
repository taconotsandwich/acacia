use acacia_audio_mixer::event::virtual_behavior::VirtualBehavior;
use acacia_audio_voice::voice::monitor::PlaybackState;
use acacia_audio_voice::{
    voice::stream::StreamingVoiceProducer, voice::stream::streaming_voice,
    voice::stream::streaming_voice_with_latency,
};

use super::*;
use acacia_audio_voice::voice::monitor::VoiceMonitorInternal;
use acacia_audio_voice::voice::stream::StreamingVoiceConsumer;
use acacia_audio_voice::voice::stream::StreamingVoiceProducerInternal;

const STREAM: VoiceId = VoiceId(9_000);

fn ring(samples: &[f32]) -> (StreamingVoiceProducer, StreamingVoiceConsumer) {
    let (mut producer, consumer) = streaming_voice(48_000, 1).expect("valid stream");
    assert_eq!(producer.write_interleaved(samples), samples.len());
    (producer, consumer)
}

fn play_stream(
    h: &mut Harness,
    settings: VirtualBehavior,
) -> (
    StreamingVoiceProducer,
    acacia_audio_voice::voice::monitor::VoiceMonitor,
) {
    let monitor = acacia_audio_voice::voice::monitor::VoiceMonitor::new(
        &[],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let (producer, stream) = ring(&ramp_samples());
    h.mixer
        .apply_command(AudioCommand::PlayStream {
            voice_id: STREAM,
            stream,
            release: None,
            start: acacia_audio_mixer::command::VoiceStart {
                monitor: Some(monitor.clone()),
                priority: 1,
                virtualization: behavior(settings),
                ..Default::default()
            },
        })
        .unwrap();
    (producer, monitor)
}

#[test]
fn a_stream_freezes_asks_once_and_takes_its_replacement_on_return() {
    let mut h = Harness::new(1, 4);
    let (old, monitor) = play_stream(&mut h, VirtualBehavior::PlayFromBeginning);
    h.render(160);
    assert!(!monitor.take_rewind());

    let high = h.tone(255);
    h.render(16);
    let held = old.buffered_frames();
    assert!(monitor.take_rewind());
    assert!(!monitor.take_rewind());
    h.render(160);
    assert!(!monitor.take_rewind(), "one request per trip away");
    assert_eq!(old.buffered_frames(), held, "a frozen stream is not read");
    assert_eq!(monitor.position_seconds(), seconds(160));

    let (new, stream) = ring(&ramp_samples());
    let new_held = new.buffered_frames();
    let mut output = [0.0; 256];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        h.mixer
            .apply_command(AudioCommand::ReplaceStream {
                voice_id: STREAM,
                stream,
                release: None,
                start_frame: 0,
                looping: false,
                loop_region: None,
                offset_seconds: 0.0,
            })
            .unwrap();
        h.mixer.render(&mut output, 128, 2, 48_000);
        h.mixer.advance_clock(128);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(
        h.mixer
            .active_voices
            .get(&STREAM)
            .unwrap()
            .pending_seek
            .is_none()
    );
    assert_eq!(monitor.position_seconds(), 0.0);
    assert!(!old.consumer_released(), "only the reclaimer lets it go");
    assert_eq!(h.mixer.drain_reclaims(), 1);
    assert!(old.consumer_released());
    assert_eq!(new.buffered_frames(), new_held, "still frozen");

    h.audio.stop(high, Fade::NONE).unwrap();
    let output = left(&h.render(256));
    assert_ramped_from(&output, 0);
    assert_eq!(monitor.position_seconds(), seconds(256));
}

#[test]
fn returning_before_the_replacement_is_primed_waits_in_silence() {
    let mut h = Harness::new(1, 4);
    let (old, monitor) = play_stream(&mut h, VirtualBehavior::PlayFromBeginning);
    h.render(160);
    let high = h.tone(255);
    h.render(16);
    assert!(monitor.take_rewind());
    let (mut new, stream) = streaming_voice_with_latency(48_000, 1, 100).unwrap();
    h.mixer
        .apply_command(AudioCommand::ReplaceStream {
            voice_id: STREAM,
            stream,
            release: None,
            start_frame: 0,
            looping: false,
            loop_region: None,
            offset_seconds: 0.0,
        })
        .unwrap();
    h.render(128);
    h.audio.stop(high, Fade::NONE).unwrap();
    assert!(h.render(64).iter().all(|sample| *sample == 0.0));
    assert!(
        h.mixer
            .active_voices
            .get(&STREAM)
            .unwrap()
            .pending_seek
            .is_some()
    );

    new.write_interleaved(&ramp_samples());
    new.prime();
    let output = left(&h.render(256));
    assert_ramped_from(&output, 0);
    assert!(!old.consumer_released(), "only the reclaimer lets it go");
    assert!(h.mixer.drain_reclaims() > 0);
    assert!(old.consumer_released());
}

#[test]
fn elapsed_and_continue_streams_keep_reading_and_never_ask_to_rewind() {
    for settings in [VirtualBehavior::Continue, VirtualBehavior::PlayFromElapsed] {
        let mut h = Harness::new(1, 4);
        let (producer, monitor) = play_stream(&mut h, settings);
        h.render(160);
        h.tone(255);
        let before = producer.buffered_frames();
        h.render(160);
        assert_eq!(producer.buffered_frames(), before - 160, "{settings:?}");
        assert_eq!(monitor.position_seconds(), seconds(320), "{settings:?}");
        assert!(!monitor.take_rewind(), "{settings:?}");
    }
}

#[test]
fn killing_a_stream_hands_it_back_only_through_the_reclaimer() {
    let mut h = Harness::new(1, 4);
    let (old, monitor) = play_stream(&mut h, VirtualBehavior::Kill);
    h.render(16);
    h.tone(255);
    let mut output = [0.0; 32];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        h.commands();
        h.mixer.render(&mut output, 16, 2, 48_000);
        h.mixer.advance_clock(16);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(monitor.read().state, PlaybackState::Evicted);
    assert!(!h.mixer.active_voices.contains_key(&STREAM));
    assert!(!monitor.take_rewind());
    assert!(!old.consumer_released());
    assert!(h.mixer.drain_reclaims() > 0);
    assert!(old.consumer_released());
}

#[cfg(feature = "wav")]
mod streamed {
    use super::*;
    use std::path::PathBuf;

    const STREAM_FRAMES: u64 = 48_000;
    const VIRTUALIZED_STREAM_REFILL_PATIENCE: std::time::Duration =
        std::time::Duration::from_secs(30);

    fn streamed_clip() -> AudioClip {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut writer = hound::WavWriter::new(&mut bytes, spec).unwrap();
        for frame in 0..STREAM_FRAMES {
            writer
                .write_sample((frame + 1) as f32 / STREAM_FRAMES as f32)
                .unwrap();
        }
        writer.finalize().unwrap();
        AudioClip::streaming_encoded(
            PathBuf::new(),
            acacia_audio_core::AudioCodec::Wav,
            bytes.into_inner().into(),
            48_000,
            1,
            STREAM_FRAMES,
            STREAM_FRAMES as f64 / 48_000.0,
        )
    }

    fn until(what: &str, h: &mut Harness, mut done: impl FnMut(&mut Harness) -> bool) {
        acacia_audio_io::workloads::wait::wait_until(
            what,
            Some(VIRTUALIZED_STREAM_REFILL_PATIENCE),
            || {
                if done(h) {
                    return Some(());
                }

                h.render(64);

                None
            },
        );
    }

    #[test]
    fn a_real_stream_rewinds_through_the_update_that_services_it() {
        let mut h = Harness::new(1, 4);
        let voice = h
            .audio
            .play_event_voice(
                &streamed_clip(),
                &WithVirtual(low_priority(), behavior(VirtualBehavior::PlayFromBeginning)),
                false,
                DuckingRamp::default(),
            )
            .unwrap();
        let monitor = h.audio.voice_monitor(voice).unwrap();
        until("the first frames", &mut h, |_| {
            monitor.position_seconds() > 0.0
        });
        let high = h.tone(255);
        h.render(64);
        let frozen = monitor.position_seconds();
        assert!(frozen > 0.0);

        h.audio.service_virtual_rewinds();
        h.commands();
        let replacing = h.mixer.active_voices.get(&voice).unwrap();
        assert!(replacing.pending_seek.is_some(), "the update sent a seek");
        h.audio.service_virtual_rewinds();
        assert!(h.receiver.is_empty(), "one seek per request");

        until("the replacement to land", &mut h, |h| {
            let voice = h.mixer.active_voices.get(&voice).unwrap();
            voice.pending_seek.is_none()
        });
        assert_eq!(monitor.position_seconds(), 0.0);

        h.audio.stop(high, Fade::NONE).unwrap();
        let output = left(&h.render(256));
        for (frame, sample) in output[..256].iter().enumerate().skip(RAMP) {
            let expected = (frame + 1) as f32 / STREAM_FRAMES as f32 * FRAC_1_SQRT_2;
            close(*sample, expected);
        }
        h.mixer.drain_reclaims();
    }
}
