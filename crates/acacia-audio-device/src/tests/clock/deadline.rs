use crate::AudioState;
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::BeatClock;
use acacia_audio_clock::clock::deadline::ScheduledTimeInternal;
use acacia_audio_clock::{AudioScheduledTime, Quantization};
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioError, AudioMemoryCategory, AudioVoiceId, clip::AudioClip};
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};
use std::sync::Arc;

struct Harness {
    audio: AudioState,
    engine: MixerEngine,
    clock: BeatClock,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
}

impl Harness {
    fn new(capacity: usize) -> Self {
        let config = AudioMixerSettings {
            mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
            sample_rate: 1_000,
            buffer_size: 16,
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(capacity);
        let audio = AudioState::new(sender, &config);
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        let clock = BeatClock::new(audio.clock_handle());
        Self {
            audio,
            engine,
            clock,
            receiver,
        }
    }

    fn at(&mut self, beat: f64) -> AudioScheduledTime {
        self.clock.schedule_beat(&self.audio, beat).unwrap()
    }

    fn play(&mut self, at: AudioScheduledTime, volume: f32) -> AudioVoiceId {
        let clip = AudioClip::buffered(Arc::from([1.0; 64]), 1_000, 1, 64, 0.064);
        self.audio
            .play(
                &clip,
                &AudioPlayOptions {
                    start_at: Some(at),
                    looping: true,
                    volume,
                    ..Default::default()
                },
            )
            .unwrap()
    }

    fn drain(&mut self) {
        while let Ok(command) = self.receiver.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
    }

    fn render<const N: usize>(&mut self) -> [f32; N] {
        self.drain();
        let mut output = [0.0; N];
        self.engine.render(&mut output, N, 1, 1_000);
        self.engine.advance_clock(N as u64);
        output
    }
}

#[test]
fn tempo_edits_move_musical_starts_while_absolute_starts_stay_fixed() {
    let mut h = Harness::new(16);
    let at = h.at(0.02);
    h.play(at.clone(), 1.0);
    h.play(AudioScheduledTime::DspSample(10), 2.0);
    assert_eq!(h.render::<5>(), [0.0; 5]);
    h.clock.set_bpm(60.0).unwrap();
    assert_eq!(
        at.deadline_sample(),
        10,
        "queued edit is not visible before render admission"
    );
    assert_eq!(
        h.render::<11>(),
        [0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 2.0, 2.0, 2.0, 2.0, 3.0]
    );
    assert_eq!(at.deadline_sample(), 15);
    h.clock.set_bpm(240.0).unwrap();
    h.drain();
    assert_eq!(at.deadline_sample(), 15, "a started boundary is frozen");
}

#[test]
fn musical_stops_follow_tempo_and_can_cross_a_pending_absolute_start() {
    let mut h = Harness::new(16);
    let stop = h.at(0.04);
    let playing = h.play(AudioScheduledTime::DspSample(0), 1.0);
    let waiting = h.play(AudioScheduledTime::DspSample(15), 2.0);
    h.audio.stop_at(playing, stop.clone(), AudioFade::IMMEDIATE).unwrap();
    h.audio.stop_at(waiting, stop.clone(), AudioFade::IMMEDIATE).unwrap();
    h.drain();
    h.clock.set_bpm(240.0).unwrap();
    assert_eq!(
        h.render::<20>(),
        [
            1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0
        ]
    );
    for id in [playing, waiting] {
        let status = h.audio.voice_monitor(id).unwrap().read();
        assert_eq!(status.state, AudioRenderState::Stopped);
        assert_eq!(status.dsp_sample, 10);
    }
}

#[test]
fn queue_failure_preserves_tempo_and_retry_publishes_all_deadlines_together() {
    let mut h = Harness::new(1);
    let first = h.at(0.02);
    let second = h.at(0.04);
    h.play(first.clone(), 1.0);
    assert!(matches!(h.clock.set_bpm(60.0), Err(AudioError::CommandQueueFull)));
    assert_eq!(h.clock.bpm(), 120.0);
    assert_eq!((first.deadline_sample(), second.deadline_sample()), (10, 20));
    h.drain();
    h.clock.set_bpm(60.0).unwrap();
    h.drain();
    assert_eq!((first.deadline_sample(), second.deadline_sample()), (20, 40));
}

#[test]
fn cloned_clocks_meter_and_ticks_do_not_retarget_existing_positions() {
    let mut h = Harness::new(16);
    let time = h.at(0.02);
    let mut clone = h.clock.clone();
    clone.set_bpm(30.0).unwrap();
    h.clock.set_signature(7, 8);
    h.clock.set_ticks_per_quarter_note(960).unwrap();
    assert!(h.receiver.is_empty());
    assert_eq!(time.deadline_sample(), 10);
    h.clock.set_bpm(60.0).unwrap();
    h.drain();
    assert_eq!(time.deadline_sample(), 20);
    let foreign = Harness::new(16);
    assert!(h.clock.schedule_beat(&foreign.audio, 1.0).is_err());
    assert!(time.validate(&foreign.audio).is_err());
}

#[test]
fn invalid_beats_and_live_position_limit_fail_without_leaking_capacity() {
    let mut h = Harness::new(16);
    for beat in [f64::NAN, f64::INFINITY, -1.0] {
        assert!(h.clock.schedule_beat(&h.audio, beat).is_err());
    }
    let mut held: Vec<_> = (0..4096).map(|index| h.at(index as f64)).collect();
    assert!(h.clock.schedule_beat(&h.audio, 1.0).is_err());
    held.pop();
    held.push(h.at(100.0));
    drop(held);
    assert!(h.clock.schedule_beat(&h.audio, 1.0).is_ok());
    for bpm in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(h.clock.set_bpm(bpm).is_err());
    }
    assert_eq!(h.clock.bpm(), 120.0);
}

#[test]
fn deadline_updates_stop_replacement_and_retirement_do_not_allocate_or_free() {
    let mut h = Harness::new(16);
    let start = h.at(0.02);
    let stop = h.at(0.04);
    let replaced = h.at(0.06);
    let voice = h.play(start, 1.0);
    h.audio.stop_at(voice, replaced, AudioFade::IMMEDIATE).unwrap();
    h.audio.stop_at(voice, stop, AudioFade::linear(0.002)).unwrap();
    h.clock.set_bpm(240.0).unwrap();
    let mut output = [0.0; 32];
    let operations = measure_memory_operations(|| {
        h.drain();
        h.engine.render(&mut output, 32, 1, 1_000);
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(output[4], 0.0);
    assert_eq!(output[5], 1.0);
    assert_eq!(
        h.audio.voice_monitor(voice).unwrap().read().state,
        AudioRenderState::Stopped
    );
    assert!(h.engine.drain_reclaims() >= 3);
}

#[test]
fn tempo_update_queued_before_a_start_is_ignored_after_the_boundary_fires() {
    let mut h = Harness::new(16);
    let time = h.at(0.01);
    h.play(time.clone(), 1.0);
    h.drain();
    h.clock.set_bpm(60.0).unwrap();
    let delayed_update = h.receiver.try_recv().unwrap();
    assert_eq!(h.render::<6>(), [0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
    h.engine.apply_command(delayed_update).unwrap();
    assert_eq!(time.deadline_sample(), 5);
}

#[test]
fn future_stop_before_musical_start_waits_for_tempo_edits_before_cancelling() {
    let mut h = Harness::new(16);
    let start = h.at(0.02);
    let voice = h.play(start, 1.0);
    h.audio
        .stop_at(voice, AudioScheduledTime::DspSample(8), AudioFade::IMMEDIATE)
        .unwrap();
    h.drain();
    h.clock.set_bpm(240.0).unwrap();
    assert_eq!(h.render::<10>(), [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0]);

    let mut h = Harness::new(16);
    let stop = h.at(0.01);
    let voice = h.play(AudioScheduledTime::DspSample(8), 1.0);
    h.audio.stop_at(voice, stop, AudioFade::IMMEDIATE).unwrap();
    h.drain();
    h.clock.set_bpm(60.0).unwrap();
    assert_eq!(
        h.render::<12>(),
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0]
    );
}

#[test]
fn several_absolute_starts_and_stops_keep_every_boundary_inside_one_block() {
    let mut h = Harness::new(16);
    let first = h.play(AudioScheduledTime::DspSample(2), 1.0);
    let second = h.play(AudioScheduledTime::DspSample(4), 2.0);
    h.audio
        .stop_at(first, AudioScheduledTime::DspSample(6), AudioFade::IMMEDIATE)
        .unwrap();
    h.audio
        .stop_at(second, AudioScheduledTime::DspSample(8), AudioFade::IMMEDIATE)
        .unwrap();
    assert_eq!(h.render::<10>(), [0.0, 0.0, 1.0, 1.0, 3.0, 3.0, 2.0, 2.0, 0.0, 0.0]);
}

#[test]
fn staggered_seeks_apply_at_their_own_ramp_boundaries_within_one_block() {
    let mut h = Harness::new(16);
    let first = h.play(AudioScheduledTime::DspSample(0), 1.0);
    let second = h.play(AudioScheduledTime::DspSample(0), 1.0);
    h.audio
        .try_send(AudioCommand::SeekVoice {
            voice_id: first,
            frame: 20,
        })
        .unwrap();
    h.render::<1>();
    h.audio
        .try_send(AudioCommand::SeekVoice {
            voice_id: second,
            frame: 30,
        })
        .unwrap();
    h.render::<10>();
    assert!((h.audio.voice_monitor(first).unwrap().position_seconds() - 0.029).abs() < 1e-9);
    assert!((h.audio.voice_monitor(second).unwrap().position_seconds() - 0.038).abs() < 1e-9);
}

#[test]
fn quantized_deadlines_retain_the_grid_beat_before_sample_rounding() {
    let mut h = Harness::new(16);
    h.clock.set_bpm(137.0).unwrap();
    h.render::<1>();
    let grid = Quantization::NextQuarterNoteTriplet;
    let time = h.clock.schedule_quantized(&h.audio, grid).unwrap();
    let fixed = h.clock.quantize(grid);
    assert_eq!(time.deadline_sample(), fixed);
    assert_eq!(fixed, h.clock.sample_for_beat(2.0 / 3.0));
    h.clock.set_bpm(60.0).unwrap();
    h.drain();
    assert_eq!(time.deadline_sample(), h.clock.sample_for_beat(2.0 / 3.0));
    assert_eq!(time.deadline_sample(), 665);
    assert_ne!(time.deadline_sample(), fixed);
}

#[test]
fn quantized_playback_follows_tempo_but_keeps_its_selected_tick() {
    let mut h = Harness::new(16);
    h.clock.set_ticks_per_quarter_note(10).unwrap();
    h.render::<5>();
    let time = h.clock.schedule_quantized(&h.audio, Quantization::NextTick).unwrap();
    assert_eq!(time.deadline_sample(), 50);
    let voice = h.play(time.clone(), 1.0);
    h.clock.set_ticks_per_quarter_note(20).unwrap();
    h.clock.set_signature(7, 8);
    h.clock.set_bpm(60.0).unwrap();
    let output = h.render::<100>();
    assert_eq!(time.deadline_sample(), 95);
    assert_eq!(&output[..90], &[0.0; 90]);
    assert_eq!(&output[90..], &[1.0; 10]);
    assert_eq!(
        h.audio.voice_monitor(voice).unwrap().read().state,
        AudioRenderState::Playing
    );
    h.clock.set_bpm(240.0).unwrap();
    h.drain();
    assert_eq!(time.deadline_sample(), 95);
}

#[test]
fn retained_quantization_matches_every_grid_and_rejects_non_grids() {
    let mut h = Harness::new(64);
    h.render::<37>();
    for grid in [
        Quantization::NextBeat,
        Quantization::NextHalfBeat,
        Quantization::NextBar,
        Quantization::NextBeatMultiple(3),
        Quantization::NextWholeNote,
        Quantization::NextHalfNote,
        Quantization::NextQuarterNote,
        Quantization::NextEighthNote,
        Quantization::NextSixteenthNote,
        Quantization::NextThirtySecondNote,
        Quantization::NextDottedWholeNote,
        Quantization::NextDottedHalfNote,
        Quantization::NextDottedQuarterNote,
        Quantization::NextDottedEighthNote,
        Quantization::NextDottedSixteenthNote,
        Quantization::NextDottedThirtySecondNote,
        Quantization::NextWholeNoteTriplet,
        Quantization::NextHalfNoteTriplet,
        Quantization::NextQuarterNoteTriplet,
        Quantization::NextEighthNoteTriplet,
        Quantization::NextSixteenthNoteTriplet,
        Quantization::NextThirtySecondNoteTriplet,
        Quantization::NextTick,
        Quantization::NextNoteDivision(7),
    ] {
        let sample = h.clock.quantize(grid);
        assert_eq!(
            h.clock.schedule_quantized(&h.audio, grid).unwrap().deadline_sample(),
            sample
        );
    }
    for grid in [
        Quantization::Immediate,
        Quantization::NextBeatMultiple(0),
        Quantization::NextNoteDivision(0),
    ] {
        assert!(h.clock.schedule_quantized(&h.audio, grid).is_err());
    }
}

#[test]
fn musical_deadline_budget_follows_the_last_retained_owner() {
    let mut h = Harness::new(16);
    let memory = h.audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    memory.set_limit(None, baseline).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            h.clock.schedule_beat(&h.audio, 1.0),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!(operations, MemoryOperations::default());
    memory.set_limit(None, u64::MAX).unwrap();
    let mut held = None;
    let operations = measure_memory_operations(|| held = Some(h.at(1.0)));
    assert_eq!(
        memory.usage(None).reserved_bytes - baseline,
        operations.allocated_bytes - operations.deallocated_bytes
    );
    let held = held.unwrap();
    drop(h.clock);
    assert_eq!(
        memory.usage(None).reserved_bytes - baseline,
        acacia_audio_core::memory::arc_storage_bytes::<acacia_audio_clock::clock::deadline::Deadline>() as u64
    );
    assert_eq!(held.deadline_sample(), 500);
    drop(held);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}

#[test]
fn rejected_tempo_budget_preserves_map_and_deadlines_until_retry() {
    let mut h = Harness::new(16);
    let first = h.at(1.0);
    let second = h.at(2.0);
    let memory = h.audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    memory
        .set_limit(
            Some(AudioMemoryCategory::Dsp),
            memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        )
        .unwrap();
    assert!(matches!(h.clock.set_bpm(60.0), Err(AudioError::MemoryBudget { .. })));
    assert_eq!(h.clock.bpm(), 120.0);
    assert_eq!((first.deadline_sample(), second.deadline_sample()), (500, 1_000));
    assert!(h.receiver.is_empty());
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    memory.set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX).unwrap();
    h.clock.set_bpm(60.0).unwrap();
    let command = h.receiver.try_recv().unwrap();
    let AudioCommand::UpdateMusicalDeadlines(update) = command else {
        panic!("deadline update");
    };
    let operations = measure_memory_operations(|| update.apply());
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!((first.deadline_sample(), second.deadline_sample()), (1_000, 2_000));
    assert!(memory.usage(None).reserved_bytes > baseline);
    drop(update);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}

#[test]
fn play_options_quantize_follows_live_beat_clock_and_validates_conflicts() {
    let mut h = Harness::new(16);
    let clip = AudioClip::buffered(Arc::from([1.0; 64]), 1_000, 1, 64, 0.064);

    assert!(matches!(
        h.audio.play(
            &clip,
            &AudioPlayOptions {
                start_at: Some(AudioScheduledTime::DspSample(10)),
                quantize: Some(Quantization::NextBeat),
                ..Default::default()
            },
        ),
        Err(AudioError::InvalidParameter { name: "quantize", .. })
    ));
    assert!(matches!(
        h.audio.play(
            &clip,
            &AudioPlayOptions {
                quantize: Some(Quantization::NextBeatMultiple(0)),
                ..Default::default()
            },
        ),
        Err(AudioError::InvalidParameter { name: "quantize", .. })
    ));
    assert!(matches!(
        h.audio.play(
            &clip,
            &AudioPlayOptions {
                quantize: Some(Quantization::NextNoteDivision(0)),
                ..Default::default()
            },
        ),
        Err(AudioError::InvalidParameter { name: "quantize", .. })
    ));

    h.clock.set_ticks_per_quarter_note(10).unwrap();
    h.render::<5>();
    let voice = h
        .audio
        .play(
            &clip,
            &AudioPlayOptions {
                quantize: Some(Quantization::NextTick),
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    h.clock.set_bpm(60.0).unwrap();
    let output = h.render::<100>();
    assert_eq!(&output[..90], &[0.0; 90]);
    assert_eq!(&output[90..], &[1.0; 10]);
    assert_eq!(
        h.audio.voice_monitor(voice).unwrap().read().state,
        AudioRenderState::Playing
    );

    let immediate = h
        .audio
        .play(
            &clip,
            &AudioPlayOptions {
                quantize: Some(Quantization::Immediate),
                ..Default::default()
            },
        )
        .unwrap();
    let output = h.render::<4>();
    assert_eq!(output, [2.0; 4]);
    assert_eq!(
        h.audio.voice_monitor(immediate).unwrap().read().state,
        AudioRenderState::Playing
    );
}
