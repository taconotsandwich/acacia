use super::*;
use crate::state::AudioStateInternal as _;
use acacia_audio_clock::{BeatClock, DspClock};
use acacia_audio_midi::MidiQueueOptions;
use acacia_audio_midi::message::MidiMessage;
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig};

fn audio() -> (AudioState, crossbeam_channel::Receiver<AudioCommand>) {
    let (tx, rx) = crossbeam_channel::bounded(32);
    (AudioState::new(tx, &AudioConfig::default()), rx)
}

fn note(key: u8) -> MidiMessage {
    MidiMessage::new(&[0x90, key, 100]).unwrap()
}

#[test]
fn schedule_orders_deadlines_and_equal_deadlines_after_cancellation_without_allocations() {
    let (audio, _rx) = audio();
    let mut scheduler = MidiScheduler::new(
        &audio,
        MidiQueueOptions {
            capacity: 4,
            max_bytes: 12,
        },
    )
    .unwrap();
    let clock = audio.clock_handle();
    let later = scheduler.schedule(20, note(1)).unwrap();
    let cancelled = scheduler.schedule(10, note(2)).unwrap();
    let first = scheduler.schedule(10, note(3)).unwrap();
    let second = scheduler.schedule(10, note(4)).unwrap();
    assert!(scheduler.cancel(cancelled));
    assert!(!scheduler.cancel(cancelled));
    assert!(scheduler.pop_due().unwrap().is_none());
    clock.advance(10);
    let mut dispatches = Vec::with_capacity(2);
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        dispatches.push(scheduler.pop_due().unwrap().unwrap());
        dispatches.push(scheduler.pop_due().unwrap().unwrap());
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(
        dispatches.iter().map(|event| event.id).collect::<Vec<_>>(),
        [first, second]
    );
    assert!(
        dispatches
            .iter()
            .all(|event| event.scheduled_sample == 10 && event.actual_sample == 10)
    );
    assert_eq!(dispatches[0].message.as_bytes(), [0x90, 3, 100]);
    clock.advance(15);
    let last = scheduler.pop_due().unwrap().unwrap();
    assert_eq!(
        (last.id, last.scheduled_sample, last.actual_sample),
        (later, 20, 25)
    );
    assert_eq!(
        scheduler.status(),
        MidiQueueStatus {
            accepted: 4,
            dispatched: 3,
            cancelled: 1,
            late: 1,
            active: true,
            ..Default::default()
        }
    );
}

#[test]
fn count_and_byte_limits_reject_atomically_and_cancel_releases_both_budgets() {
    let (audio, _rx) = audio();
    for options in [
        MidiQueueOptions {
            capacity: 2,
            max_bytes: 3,
        },
        MidiQueueOptions {
            capacity: 1,
            max_bytes: 10,
        },
    ] {
        let mut scheduler = MidiScheduler::new(&audio, options).unwrap();
        let first = scheduler.schedule(0, note(60)).unwrap();
        assert!(scheduler.schedule(0, note(61)).is_err());
        assert_eq!(
            (scheduler.status().pending, scheduler.status().pending_bytes),
            (1, 3)
        );
        assert_eq!(scheduler.status().rejected, 1);
        assert!(scheduler.cancel(first));
        let next = scheduler.schedule(0, note(62)).unwrap();
        assert_ne!(first, next);
        assert_eq!(scheduler.clear(), 1);
        assert_eq!(scheduler.clear(), 0);
        assert_eq!(scheduler.status().pending_bytes, 0);
        assert_eq!(scheduler.status().cancelled, 2);
    }
    for options in [
        MidiQueueOptions {
            capacity: 0,
            max_bytes: 1,
        },
        MidiQueueOptions {
            capacity: 1,
            max_bytes: 0,
        },
        MidiQueueOptions {
            capacity: 65537,
            max_bytes: 1,
        },
        MidiQueueOptions {
            capacity: 1,
            max_bytes: 67_108_865,
        },
    ] {
        assert!(MidiScheduler::new(&audio, options).is_err());
    }
}

#[test]
fn pause_holds_due_messages_and_clocks_retain_full_width_deadlines() {
    let (audio, _rx) = audio();
    let clock = audio.clock_handle();
    let mut scheduler = MidiScheduler::new(&audio, Default::default()).unwrap();
    clock.advance(u64::MAX - 1);
    scheduler.schedule(u64::MAX, note(60)).unwrap();
    assert!(scheduler.pop_due().unwrap().is_none());
    clock.advance(1);
    clock.set_paused(true);
    assert!(scheduler.pop_due().unwrap().is_none());
    clock.set_paused(false);
    let event = scheduler.pop_due().unwrap().unwrap();
    assert_eq!(event.actual_sample, u64::MAX);
    assert_eq!(event.scheduled_sample, u64::MAX);
    assert_eq!(scheduler.status().late, 0);
}

#[test]
fn musical_deadlines_follow_accepted_tempo_edits_and_reorder_against_absolute_samples() {
    let (audio, rx) = audio();
    let clock = audio.clock_handle();
    let mut beats = BeatClock::new(clock.clone());
    let at = beats.schedule_beat(&audio, 1.0).unwrap();
    let mut scheduler = MidiScheduler::new(&audio, Default::default()).unwrap();
    let musical = scheduler.schedule(at.clone(), note(60)).unwrap();
    let absolute = scheduler.schedule(36000, note(61)).unwrap();
    beats.set_bpm(60.0).unwrap();
    assert_eq!(at.dsp_sample(), 24000);
    let AudioCommand::UpdateMusicalDeadlines(update) = rx.recv().unwrap() else {
        panic!("tempo update");
    };
    update.apply();
    assert_eq!(at.dsp_sample(), 48000);
    clock.advance(36000);
    assert_eq!(scheduler.pop_due().unwrap().unwrap().id, absolute);
    assert!(scheduler.pop_due().unwrap().is_none());
    clock.advance(12000);
    let event = scheduler.pop_due().unwrap().unwrap();
    assert_eq!(
        (event.id, event.scheduled_sample, event.actual_sample),
        (musical, 48000, 48000)
    );
}

#[test]
fn foreign_clocks_and_foreign_event_ids_do_not_affect_pending_work() {
    let (first, _rx) = audio();
    let (second, _rx2) = audio();
    let mut beats = BeatClock::new(first.clock_handle());
    let at = beats.schedule_beat(&first, 1.0).unwrap();
    let mut a = MidiScheduler::new(&first, Default::default()).unwrap();
    let mut b = MidiScheduler::new(&second, Default::default()).unwrap();
    assert!(b.schedule(at, note(60)).is_err());
    let a_id = a.schedule(0, note(60)).unwrap();
    let b_id = b.schedule(0, note(61)).unwrap();
    assert_ne!(a_id, b_id);
    assert!(!a.cancel(b_id));
    assert!(!b.cancel(a_id));
    assert_eq!(a.pop_due().unwrap().unwrap().id, a_id);
    assert_eq!(b.pop_due().unwrap().unwrap().id, b_id);
}

#[test]
fn retired_runtime_refuses_dispatch_and_admission_but_allows_cancellation() {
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
        std::sync::Arc::new(DspClock::new(config.sample_rate)),
        Default::default(),
        reclaim_rx,
        control.clone(),
        generation,
        true,
        &config,
    )
    .unwrap();
    let mut scheduler = MidiScheduler::new(&state, Default::default()).unwrap();
    let id = scheduler.schedule(0, note(60)).unwrap();
    assert!(state.request_stop_all());
    assert!(!scheduler.status().active);
    assert!(scheduler.pop_due().is_err());
    assert!(scheduler.schedule(0, note(61)).is_err());
    assert!(MidiScheduler::new(&state, Default::default()).is_err());
    assert!(scheduler.cancel(id));
    assert_eq!(scheduler.status().pending_bytes, 0);
    control.begin_generation();
    assert!(
        !scheduler.status().active,
        "a new runtime cannot revive an old MIDI queue"
    );
}

#[path = "schedule_memory.rs"]
mod memory;
