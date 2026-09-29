use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(super) fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
        .expect("musical deadline identity exhausted")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedDeadline {
    pub id: u64,
    pub beat: f64,
    pub sample: u64,
    pub triggered: bool,
}

impl RecordedDeadline {
    pub(crate) fn validate(&self) -> Result<(), AudioError> {
        if self.id == 0 || !self.beat.is_finite() || self.beat < 0.0 {
            Err(invalid("invalid recorded musical boundary"))
        } else {
            Ok(())
        }
    }
}

impl Deadline {
    fn record(&self) -> RecordedDeadline {
        RecordedDeadline {
            id: self.id,
            beat: self.beat,
            sample: self.sample.load(Ordering::Acquire),
            triggered: self.triggered.load(Ordering::Acquire),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecordedScheduledTime {
    DspSample {
        sample: u64,
    },
    Musical {
        deadline: RecordedDeadline,
        offset_frames: u64,
    },
}

impl From<&ScheduledTime> for RecordedScheduledTime {
    fn from(time: &ScheduledTime) -> Self {
        match time {
            ScheduledTime::DspSample(sample) => Self::DspSample { sample: *sample },
            ScheduledTime::Musical(time) => Self::Musical {
                deadline: time.point.record(),
                offset_frames: time.offset_frames,
            },
        }
    }
}

impl RecordedScheduledTime {
    pub(crate) fn validate(&self) -> Result<(), AudioError> {
        if let Self::Musical { deadline, .. } = self {
            deadline.validate()?;
        }
        Ok(())
    }
}

impl Serialize for ScheduledTime {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        RecordedScheduledTime::from(self).serialize(serializer)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedDeadlineUpdate {
    pub deadline: RecordedDeadline,
    pub sample: u64,
}

impl Serialize for DeadlineUpdate {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(|(point, sample)| RecordedDeadlineUpdate {
            deadline: point.record(),
            sample: *sample,
        }))
    }
}

/// All references to one recorded deadline share the same replay atomics.
/// These are created on the replay control thread, before mixer dispatch.
pub(crate) struct ReplaySchedule {
    clock: Arc<DspClock>,
    points: BTreeMap<u64, Arc<Deadline>>,
}

impl ReplaySchedule {
    pub(crate) fn new(clock: Arc<DspClock>) -> Self {
        Self {
            clock,
            points: BTreeMap::new(),
        }
    }

    fn point(&mut self, record: RecordedDeadline) -> Result<Arc<Deadline>, AudioError> {
        record.validate()?;
        if let Some(point) = self.points.get(&record.id) {
            if point.beat != record.beat {
                return Err(invalid("recorded boundary identity changes beat"));
            }
            return Ok(Arc::clone(point));
        }
        if self.points.len() >= 1_000_000 {
            return Err(invalid("too many recorded musical boundaries"));
        }
        let point = Arc::new(Deadline {
            id: record.id,
            beat: record.beat,
            sample: AtomicU64::new(record.sample),
            triggered: AtomicBool::new(record.triggered),
            clock: Arc::clone(&self.clock),
            generation: 0,
        });
        self.points.insert(record.id, Arc::clone(&point));
        Ok(point)
    }

    pub(crate) fn time(
        &mut self,
        record: RecordedScheduledTime,
    ) -> Result<ScheduledTime, AudioError> {
        Ok(match record {
            RecordedScheduledTime::DspSample { sample } => ScheduledTime::DspSample(sample),
            RecordedScheduledTime::Musical {
                deadline,
                offset_frames,
            } => ScheduledTime::Musical(MusicalTime {
                point: self.point(deadline)?,
                offset_frames,
            }),
        })
    }

    pub(crate) fn update(
        &mut self,
        updates: Vec<RecordedDeadlineUpdate>,
    ) -> Result<DeadlineUpdate, AudioError> {
        if updates.len() > 4096 {
            return Err(invalid("too many musical updates in one command"));
        }
        let points = updates
            .into_iter()
            .map(|update| Ok((self.point(update.deadline)?, update.sample)))
            .collect::<Result<Box<[_]>, AudioError>>()?;
        Ok(DeadlineUpdate(points))
    }
}
