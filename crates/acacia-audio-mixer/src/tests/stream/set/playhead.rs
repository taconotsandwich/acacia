use super::*;
use crate::mixer::state::MixerEngine;
use crate::{AudioCommand, AudioMixerSettings, VoiceStart};
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::RenderLimits;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_voice::voice::monitor::AudioVoiceMonitorInternal;

const RATE: u32 = 1_000;
const FRAMES: usize = 4_096;

fn ramp(frame: usize) -> f32 {
    frame as f32 / FRAMES as f32
}

/// Decode the ramp clip from `start` the way the driver does for a
/// `StreamOpen`, taking a permit under `slots`, and return the consumers
/// the mixer command carries.
fn open(
    set: &mut StreamSet,
    count: &Arc<StreamCounter>,
    start: u64,
    looping: bool,
    region: Option<std::ops::Range<u64>>,
    slots: usize,
) -> (StreamingVoiceConsumer, Option<StreamingVoiceConsumer>) {
    let (producer, stream) = streaming_voice_with_latency(RATE, 1, 100).unwrap();
    let (release, outro) = match &region {
        Some(region) if region.end < FRAMES as u64 => {
            let (producer, consumer) = streaming_voice_with_latency(RATE, 1, 100).unwrap();
            (Some(producer), Some(consumer))
        }
        _ => (None, None),
    };
    set.open(
        StreamRequest {
            restart: None,
            buffers: acacia_audio_codec::stream::buffers::AudioStreamBufferOptions {
                decode_frames: 1024,
                // The synchronous fixture refills between 64-frame callbacks; its
                // 100-frame ring must target enough PCM to cover the whole callback.
                refill_percent: 100,
                ..Default::default()
            },
            source: source(FRAMES, RATE),
            codec: AudioCodec::Wav,
            source_rate: RATE,
            start_frame: start,
            looping,
            loop_region: region,
            release,
            producer,
            permit: StreamPermit::acquire(count, slots).unwrap(),
        }
        .prepare()
        .unwrap(),
    );
    (stream, outro)
}

fn engine() -> MixerEngine {
    let mut engine = MixerEngine::new_from_config(&AudioMixerSettings::default());
    engine.prepare_render(RenderLimits::new(64, 1), RATE).unwrap();
    engine
}

fn fill(set: &mut StreamSet) {
    for _ in 0..8 {
        set.pump(1_024, false);
    }
}

fn play(
    engine: &mut MixerEngine,
    set: &mut StreamSet,
    count: &Arc<StreamCounter>,
    start: u64,
    region: Option<std::ops::Range<u64>>,
    monitor: Option<acacia_audio_voice::voice::monitor::AudioVoiceMonitor>,
) {
    let (stream, release) = open(set, count, start, region.is_some(), region.clone(), 1);
    engine
        .apply_command(AudioCommand::PlayStream {
            voice_id: AudioVoiceId::from_raw(1),
            stream,
            release,
            start: VoiceStart {
                monitor,
                start_frame: start,
                looping: region.is_some(),
                loop_region: region,
                ..VoiceStart::default()
            },
        })
        .unwrap();
    fill(set);
}

fn replace(
    engine: &mut MixerEngine,
    streams: (StreamingVoiceConsumer, Option<StreamingVoiceConsumer>),
    start_frame: u64,
    loop_region: Option<std::ops::Range<u64>>,
    offset_seconds: f64,
) {
    engine
        .apply_command(AudioCommand::ReplaceStream {
            voice_id: AudioVoiceId::from_raw(1),
            stream: streams.0,
            release: streams.1,
            start_frame,
            looping: loop_region.is_some(),
            loop_region,
            offset_seconds,
        })
        .unwrap();
}

/// Render in 64-frame callbacks with the worker refilling in between.
fn render(engine: &mut MixerEngine, set: &mut StreamSet, frames: usize) -> Vec<f32> {
    let mut output = vec![0.0; frames];
    for block in output.chunks_mut(64) {
        engine.render(block, block.len(), 1, RATE);
        engine.advance_clock(block.len() as u64);
        set.pump(1_024, false);
    }
    output
}

#[test]
fn a_seek_on_a_plain_stream_reopens_the_decoder_and_reports_clip_seconds() {
    let mut set = StreamSet::new(
        2,
        AudioDiagnostics::default(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    let mut engine = engine();
    let monitor = acacia_audio_voice::voice::monitor::AudioVoiceMonitor::from_cues(
        &[
            acacia_audio_core::AudioCue {
                frame: 2000,
                ..Default::default()
            },
            acacia_audio_core::AudioCue {
                frame: 2010,
                ..Default::default()
            },
        ],
        RATE,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    play(&mut engine, &mut set, &count, 0, None, Some(monitor.clone()));
    let before = render(&mut engine, &mut set, 64);
    assert_eq!(before[63], ramp(63));

    // The game side decodes the clip again from frame 2 000 in the extra
    // slot a replacement may take and tells the mixer the clip offset.
    let streams = open(&mut set, &count, 2_000, false, None, 2);
    assert!(streams.1.is_none());
    assert_eq!(count.load(Ordering::Acquire), 2);
    fill(&mut set);
    replace(&mut engine, streams, 0, None, 2.0);
    let output = render(&mut engine, &mut set, 64);

    // A two-frame ramp at 1 kHz: out over frames 0..2, in over frames 2..4.
    assert_eq!(output[1], 0.0);
    for (frame, sample) in output.iter().enumerate().skip(3) {
        assert_eq!(*sample, ramp(2_000 + frame - 2), "frame {frame}");
    }
    assert!((monitor.position_seconds() - 2.062).abs() < 1e-9);
    assert_eq!(
        monitor.read_marker(),
        Some(acacia_audio_voice::voice::monitor::AudioVoiceMarker {
            index: 0,
            dsp_sample: 66
        })
    );
    assert_eq!(
        monitor.read_marker(),
        Some(acacia_audio_voice::voice::monitor::AudioVoiceMarker {
            index: 1,
            dsp_sample: 76
        })
    );
    assert_eq!(monitor.read_marker(), None);
    assert_eq!(engine.drain_reclaims(), 1);
    set.pump(0, false);
    assert_eq!(count.load(Ordering::Acquire), 1);
}

#[test]
fn a_seek_inside_a_looping_region_reopens_it_and_still_keys_off_into_the_outro() {
    let mut set = StreamSet::new(
        2,
        AudioDiagnostics::default(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    let mut engine = engine();
    play(&mut engine, &mut set, &count, 100, Some(100..200), None);
    let before = render(&mut engine, &mut set, 64);
    assert_eq!(before[63], ramp(163));

    let streams = open(&mut set, &count, 120, true, Some(100..200), 2);
    assert!(streams.1.is_some());
    fill(&mut set);
    replace(&mut engine, streams, 120, Some(100..200), 0.0);
    let output = render(&mut engine, &mut set, 128);

    for (frame, sample) in output.iter().enumerate().skip(3) {
        assert_eq!(*sample, ramp(100 + (20 + frame - 2) % 100), "frame {frame}");
    }
    assert_eq!(engine.drain_reclaims(), 2);
    set.pump(0, false);
    assert_eq!(count.load(Ordering::Acquire), 1);

    engine
        .apply_command(AudioCommand::KeyOffVoice {
            voice_id: AudioVoiceId::from_raw(1),
        })
        .unwrap();
    let output = render(&mut engine, &mut set, 64);

    // 126 frames after landing on 120 the voice sits at 146; 54 body frames
    // remain before the outro continues from 200.
    for (frame, sample) in output.iter().enumerate() {
        assert_eq!(*sample, ramp(146 + frame), "frame {frame}");
    }
}

#[test]
fn a_new_region_ahead_of_the_playhead_plays_into_it_and_then_loops_there() {
    let mut set = StreamSet::new(
        2,
        AudioDiagnostics::default(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    let mut engine = engine();
    play(&mut engine, &mut set, &count, 100, Some(100..200), None);
    render(&mut engine, &mut set, 64);

    let streams = open(&mut set, &count, 150, true, Some(300..400), 2);
    fill(&mut set);
    replace(&mut engine, streams, 150, Some(300..400), 0.0);
    let output = render(&mut engine, &mut set, 320);

    for (frame, sample) in output.iter().enumerate().skip(3) {
        let source = 150 + frame - 2;
        let expected = if source < 400 {
            source
        } else {
            300 + (source - 300) % 100
        };
        assert_eq!(*sample, ramp(expected), "frame {frame}");
    }
}

#[test]
fn a_second_seek_before_the_first_stream_primes_retires_the_first_stream() {
    let mut set = StreamSet::new(
        3,
        AudioDiagnostics::default(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    let mut engine = engine();
    play(&mut engine, &mut set, &count, 0, None, None);
    render(&mut engine, &mut set, 64);

    // Without a pump the first replacement never primes, so the voice
    // waits at silence once its ramp is down.
    let streams = open(&mut set, &count, 1_000, false, None, 3);
    replace(&mut engine, streams, 0, None, 1.0);
    let mut silent = [0.0; 64];
    engine.render(&mut silent, 64, 1, RATE);
    engine.advance_clock(64);
    assert!(silent[1..].iter().all(|sample| *sample == 0.0));
    assert_eq!(count.load(Ordering::Acquire), 2);

    let streams = open(&mut set, &count, 2_000, false, None, 3);
    replace(&mut engine, streams, 0, None, 2.0);
    assert_eq!(engine.drain_reclaims(), 1);
    fill(&mut set);
    assert_eq!(count.load(Ordering::Acquire), 2);
    let output = render(&mut engine, &mut set, 64);

    for (frame, sample) in output.iter().enumerate().skip(1) {
        assert_eq!(*sample, ramp(2_000 + frame), "frame {frame}");
    }
}
