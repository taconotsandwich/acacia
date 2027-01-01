use super::*;
use std::sync::Mutex;

#[derive(Default)]
struct Sink {
    memory: AudioMemory,
    published: Mutex<Vec<usize>>,
}

impl DeadlineSink for Sink {
    fn memory(&self) -> &AudioMemory {
        &self.memory
    }

    fn publish_deadline_update(&self, update: DeadlineUpdate) -> Result<(), AudioError> {
        self.published.lock().unwrap().push(update.0.len());
        update.apply();
        Ok(())
    }
}

struct Host {
    clock: Arc<DspClock>,
    sink: Arc<Sink>,
}

impl ScheduleHost for Host {
    fn clock_handle(&self) -> Arc<DspClock> {
        Arc::clone(&self.clock)
    }

    fn deadline_sink(&self) -> Arc<dyn DeadlineSink> {
        self.sink.clone()
    }

    fn schedule_generation(&self) -> u64 {
        0
    }
}

fn host() -> (Host, BeatClock) {
    let clock = Arc::new(DspClock::new(48_000));
    let beat_clock = BeatClock::new(Arc::clone(&clock));
    let host = Host {
        clock,
        sink: Arc::default(),
    };
    (host, beat_clock)
}

fn deadline(id: u64, beat: f64) -> RecordedDeadline {
    RecordedDeadline {
        id,
        beat,
        sample: 0,
        triggered: false,
    }
}

fn musical(deadline: RecordedDeadline) -> RecordedScheduledTime {
    RecordedScheduledTime::Musical {
        deadline,
        offset_frames: 0,
    }
}

#[test]
fn a_tempo_edit_moves_only_held_deadlines_that_have_not_played() {
    let (host, mut clock) = host();
    let held = clock.schedule_beat(&host, 4.0).unwrap();
    drop(clock.schedule_beat(&host, 8.0).unwrap());
    let played = clock.schedule_beat(&host, 12.0).unwrap();
    played.trigger();
    assert_eq!((held.deadline_sample(), played.deadline_sample()), (96_000, 288_000));

    clock.set_bpm(240.0).unwrap();
    assert_eq!(*host.sink.published.lock().unwrap(), [1]);
    assert_eq!((held.deadline_sample(), played.deadline_sample()), (48_000, 288_000));

    held.trigger();
    clock.set_bpm(60.0).unwrap();
    assert_eq!(*host.sink.published.lock().unwrap(), [1]);
    assert_eq!(held.deadline_sample(), 48_000);
}

#[test]
fn each_scheduled_deadline_has_its_own_identity_in_a_replay() {
    let (host, mut clock) = host();
    let first = clock.schedule_beat(&host, 1.0).unwrap();
    let second = clock.schedule_beat(&host, 2.0).unwrap();
    let (RecordedScheduledTime::Musical { deadline: one, .. }, RecordedScheduledTime::Musical { deadline: two, .. }) = (
        RecordedScheduledTime::from(&first),
        RecordedScheduledTime::from(&second),
    ) else {
        panic!("a scheduled beat records as musical time");
    };
    assert_ne!(one.id, two.id);

    let memory = AudioMemory::default();
    let mut replay = ReplaySchedule::new(Arc::new(DspClock::new(48_000)), &memory);
    let first = replay.time(musical(one)).unwrap();
    let second = replay.time(musical(two)).unwrap();
    assert_eq!((first.deadline_sample(), second.deadline_sample()), (24_000, 48_000));
}

#[test]
fn a_replay_refuses_a_deadline_without_identity_or_a_finite_nonnegative_beat() {
    let memory = AudioMemory::default();
    let mut replay = ReplaySchedule::new(Arc::new(DspClock::new(48_000)), &memory);
    for record in [
        deadline(0, 1.0),
        deadline(1, -1.0),
        deadline(1, f64::NAN),
        deadline(1, f64::INFINITY),
    ] {
        assert!(record.validate().is_err(), "{record:?}");
        assert!(musical(record.clone()).validate().is_err(), "{record:?}");
        assert!(replay.time(musical(record.clone())).is_err(), "{record:?}");
        assert!(
            replay
                .update(vec![RecordedDeadlineUpdate {
                    deadline: record,
                    sample: 0,
                }])
                .is_err()
        );
    }
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert!(deadline(1, 0.0).validate().is_ok());
    assert!(RecordedScheduledTime::DspSample { sample: 0 }.validate().is_ok());
}
