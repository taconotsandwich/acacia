use super::*;
use crate::AudioState;
use crate::state::AudioStateInternal as _;
use acacia_audio_clock::BeatClock;
use acacia_audio_clock::DspClock;
use acacia_audio_midi::file::MidiFileEventKind;
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig};
use std::sync::Arc;

fn audio() -> (AudioState, crossbeam_channel::Receiver<AudioCommand>) {
    let (tx, rx) = crossbeam_channel::bounded(32);
    (AudioState::new(tx, &AudioConfig::default()), rx)
}

fn timeline() -> MidiFileTimeline {
    MidiFile::parse(
        &acacia_audio_core::AudioMemory::default(),
        &smf(
            0,
            24_000,
            &[&[0, 0x90, 60, 100, 10, 0x80, 60, 0, 10, 0xff, 0x2f, 0]],
        ),
        MidiFileOptions::default(),
    )
    .unwrap()
    .timeline(0, 48_000)
    .unwrap()
}

fn take(playback: &mut MidiFilePlayback) -> (u64, u64, u64, u64) {
    let event = playback.pop_due().unwrap().unwrap();
    (
        event.scheduled_sample,
        event.actual_sample,
        event.iteration,
        event.event.sample,
    )
}

#[test]
fn scheduled_start_lateness_and_end_events_are_allocation_free() {
    let (audio, _rx) = audio();
    let clock = audio.clock_handle();
    let mut player = MidiFilePlayback::new(&audio, timeline(), 100).unwrap();
    assert!(player.pop_due().unwrap().is_none());
    clock.advance(99);
    assert!(player.pop_due().unwrap().is_none());
    clock.advance(1);
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert_eq!(take(&mut player), (100, 100, 0, 0));
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    clock.advance(25);
    assert_eq!(take(&mut player), (110, 125, 0, 10));
    let end = player.pop_due().unwrap().unwrap();
    assert_eq!(end.scheduled_sample, 120);
    assert!(matches!(
        end.event.event.kind,
        MidiFileEventKind::Meta { kind: 0x2f, .. }
    ));
    let status = player.status().unwrap();
    assert_eq!(
        (status.dispatched, status.late, status.position_frame),
        (3, 2, 20)
    );
    assert!(status.finished);
    assert!(player.pop_due().unwrap().is_none());
}

#[test]
fn refused_destination_does_not_advance_the_cursor_or_counters() {
    let (audio, _rx) = audio();
    let mut player = MidiFilePlayback::new(&audio, timeline(), 0).unwrap();
    let before = player.status().unwrap();
    let mut bytes = 0;
    assert!(
        player
            .pop_due_if(|event| {
                let MidiFileEventKind::Channel(message) = &event.event.event.kind else {
                    panic!()
                };
                bytes = message.as_bytes().len();
                false
            })
            .unwrap()
            .is_none()
    );
    assert_eq!(bytes, 3);
    assert_eq!(player.status().unwrap(), before);
    assert_eq!(take(&mut player), (0, 0, 0, 0));
}

#[test]
fn local_pause_holds_pending_delay_and_global_pause_holds_due_events() {
    let (audio, _rx) = audio();
    let clock = audio.clock_handle();
    let mut player = MidiFilePlayback::new(&audio, timeline(), 100).unwrap();
    clock.advance(50);
    player.set_paused(true).unwrap();
    player.set_paused(true).unwrap();
    clock.advance(100);
    assert_eq!(player.status().unwrap().position_frame, 0);
    assert!(player.pop_due().unwrap().is_none());
    player.set_paused(false).unwrap();
    player.set_paused(false).unwrap();
    clock.advance(49);
    assert!(player.pop_due().unwrap().is_none());
    clock.advance(1);
    assert_eq!(take(&mut player), (200, 200, 0, 0));
    clock.advance(10);
    clock.set_paused(true);
    assert!(player.status().unwrap().paused);
    assert!(player.pop_due().unwrap().is_none());
    clock.advance(200);
    assert_eq!(clock.current_samples(), 210);
    clock.set_paused(false);
    assert_eq!(take(&mut player), (210, 210, 0, 10));
}

#[test]
fn seeking_while_pending_paused_or_finished_rearms_the_selected_frame() {
    let (audio, _rx) = audio();
    let clock = audio.clock_handle();
    let mut player = MidiFilePlayback::new(&audio, timeline(), 100).unwrap();
    player.seek(10).unwrap();
    assert_eq!(player.status().unwrap().position_frame, 10);
    clock.advance(100);
    assert_eq!(take(&mut player), (100, 100, 0, 10));
    player.set_paused(true).unwrap();
    clock.advance(200);
    player.seek(0).unwrap();
    assert_eq!(player.status().unwrap().position_frame, 0);
    assert!(player.pop_due().unwrap().is_none());
    player.set_paused(false).unwrap();
    assert_eq!(take(&mut player), (300, 300, 0, 0));
    clock.advance(20);
    assert_eq!(take(&mut player), (310, 320, 0, 10));
    assert_eq!(take(&mut player), (320, 320, 0, 20));
    assert!(player.status().unwrap().finished);
    assert!(player.set_looping(true).is_err());
    player.seek(20).unwrap();
    assert!(!player.status().unwrap().finished);
    assert_eq!(take(&mut player), (320, 320, 0, 20));
    let before = player.status().unwrap();
    assert!(player.seek(21).is_err());
    assert_eq!(player.status().unwrap(), before);
}

#[test]
fn loops_deliver_end_before_restart_and_disabling_loop_finishes_the_current_iteration() {
    let (audio, _rx) = audio();
    let clock = audio.clock_handle();
    let mut player = MidiFilePlayback::new(&audio, timeline(), 0).unwrap();
    player.set_looping(true).unwrap();
    clock.advance(20);
    assert_eq!(take(&mut player), (0, 20, 0, 0));
    assert_eq!(take(&mut player), (10, 20, 0, 10));
    assert_eq!(take(&mut player), (20, 20, 0, 20));
    assert_eq!(take(&mut player), (20, 20, 1, 0));
    assert!(player.pop_due().unwrap().is_none());
    player.set_looping(false).unwrap();
    clock.advance(10);
    assert_eq!(player.status().unwrap().position_frame, 10);
    assert_eq!(take(&mut player), (30, 30, 1, 10));
    clock.advance(10);
    assert_eq!(take(&mut player), (40, 40, 1, 20));
    assert!(player.status().unwrap().finished);
    assert_eq!(player.status().unwrap().position_frame, 20);
    let empty = MidiFile::parse(
        &acacia_audio_core::AudioMemory::default(),
        &smf(0, 96, &[&[0, 0xff, 0x2f, 0]]),
        MidiFileOptions::default(),
    )
    .unwrap()
    .timeline(0, 48_000)
    .unwrap();
    let mut zero = MidiFilePlayback::new(&audio, empty, 40).unwrap();
    assert!(zero.set_looping(true).is_err());
    assert_eq!(take(&mut zero), (40, 40, 0, 0));
    assert!(zero.status().unwrap().finished);
}

#[test]
fn musical_start_follows_tempo_until_consumed_then_file_time_is_independent() {
    let (audio, rx) = audio();
    let clock = audio.clock_handle();
    let mut beats = BeatClock::new(clock.clone());
    let at = beats.schedule_beat(&audio, 1.0).unwrap();
    let mut player = MidiFilePlayback::new(&audio, timeline(), at).unwrap();
    beats.set_bpm(60.0).unwrap();
    let AudioCommand::UpdateMusicalDeadlines(update) = rx.recv().unwrap() else {
        panic!()
    };
    update.apply();
    clock.advance(24_000);
    assert!(player.pop_due().unwrap().is_none());
    clock.advance(24_000);
    assert_eq!(take(&mut player), (48_000, 48_000, 0, 0));
    beats.set_bpm(120.0).unwrap();
    let AudioCommand::UpdateMusicalDeadlines(update) = rx.recv().unwrap() else {
        panic!()
    };
    update.apply();
    clock.advance(10);
    assert_eq!(take(&mut player), (48_010, 48_010, 0, 10));
}

#[test]
fn paused_musical_start_keeps_its_remaining_delay_across_tempo_edits() {
    let (audio, rx) = audio();
    let clock = audio.clock_handle();
    let mut beats = BeatClock::new(clock.clone());
    let at = beats.schedule_beat(&audio, 1.0).unwrap();
    let mut player = MidiFilePlayback::new(&audio, timeline(), at).unwrap();
    clock.advance(12_000);
    player.set_paused(true).unwrap();
    beats.set_bpm(60.0).unwrap();
    let AudioCommand::UpdateMusicalDeadlines(update) = rx.recv().unwrap() else {
        panic!()
    };
    update.apply();
    clock.advance(20_000);
    assert_eq!(player.status().unwrap().position_frame, 0);
    player.set_paused(false).unwrap();
    clock.advance(11_999);
    assert!(player.pop_due().unwrap().is_none());
    clock.advance(1);
    assert_eq!(take(&mut player), (44_000, 44_000, 0, 0));
}

#[test]
fn invalid_clock_rate_foreign_clock_and_overflow_are_rejected() {
    let (first, _rx) = audio();
    let (second, _rx2) = audio();
    let mut beats = BeatClock::new(first.clock_handle());
    assert!(
        MidiFilePlayback::new(
            &second,
            timeline(),
            beats.schedule_beat(&first, 1.0).unwrap()
        )
        .is_err()
    );
    let wrong = MidiFile::parse(
        &acacia_audio_core::AudioMemory::default(),
        &smf(0, 96, &[&[0, 0xff, 0x2f, 0]]),
        MidiFileOptions::default(),
    )
    .unwrap()
    .timeline(0, 44_100)
    .unwrap();
    assert!(MidiFilePlayback::new(&first, wrong, 0).is_err());
    assert!(MidiFilePlayback::new(&first, timeline(), u64::MAX - 19).is_err());
    let clock = first.clock_handle();
    let mut player = MidiFilePlayback::new(&first, timeline(), 0).unwrap();
    player.set_paused(true).unwrap();
    clock.advance(u64::MAX - 10);
    assert!(player.set_paused(false).is_err());
    assert!(player.status().unwrap().paused);
    assert_eq!(player.status().unwrap().position_frame, 0);
}

#[test]
fn stopped_and_retired_playback_cannot_dispatch_or_be_revived() {
    let config = AudioConfig::default();
    let control = acacia_audio_io::runtime_control::AudioRuntimeControl::new(Default::default());
    let generation = control.begin_generation();
    let (tx, _rx) = acacia_audio_clock::transport::runtime_channel(4);
    let (_reclaim_tx, reclaim_rx) = acacia_audio_mixer::mixer::reclaim::reclaim_channel(
        4,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let state = AudioState::from_runtime(
        tx,
        Arc::new(DspClock::new(config.sample_rate)),
        Default::default(),
        reclaim_rx,
        control.clone(),
        generation,
        true,
        &config,
    )
    .unwrap();
    let mut player = MidiFilePlayback::new(&state, timeline(), 0).unwrap();
    player.stop();
    player.stop();
    assert!(player.status().unwrap().stopped);
    assert!(player.pop_due().unwrap().is_none());
    assert!(player.seek(0).is_err());
    assert!(player.set_looping(true).is_err());
    let mut retired = MidiFilePlayback::new(&state, timeline(), 0).unwrap();
    assert!(state.request_stop_all());
    assert!(!retired.status().unwrap().active);
    assert!(retired.pop_due().is_err());
    assert!(retired.seek(0).is_err());
    assert!(retired.set_paused(true).is_err());
    assert!(MidiFilePlayback::new(&state, timeline(), 0).is_err());
    control.begin_generation();
    assert!(!retired.status().unwrap().active);
    retired.stop();
}

use acacia_audio_midi::file::{MidiFile, MidiFileOptions};
use acacia_benchmark_support::midi_file_fixture::smf;
