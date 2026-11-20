use super::*;
use serde::{Deserialize, Serialize};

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
    test_access! {
        pub(crate) fn validate(&self) -> Result<(), AudioError> {
            if self.id == 0 || !self.beat.is_finite() || self.beat < 0.0 {
                Err(invalid("invalid recorded musical boundary"))
            } else {
                Ok(())
            }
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
    test_access! {
        pub(crate) fn validate(&self) -> Result<(), AudioError> {
            if let Self::Musical { deadline, .. } = self {
                deadline.validate()?;
            }
            Ok(())
        }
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
test_access! {

/// All references to one recorded deadline share the same replay atomics.
/// These are created on the replay control thread, before mixer dispatch.
pub(crate) struct ReplaySchedule {
    clock: Arc<DspClock>,
    points: DspVec<Arc<Deadline>>,
    memory: AudioMemory,
}
}

impl ReplaySchedule {
    test_access! {
        pub(crate) fn new(clock: Arc<DspClock>, memory: &AudioMemory) -> Self {
            Self {
                clock,
                points: DspVec::default(),
                memory: memory.clone(),
            }
        }
    }

    fn point(&mut self, record: RecordedDeadline) -> Result<Arc<Deadline>, AudioError> {
        record.validate()?;
        let index = match self
            .points
            .binary_search_by_key(&record.id, |point| point.id)
        {
            Ok(index) => {
                let point = &self.points[index];
                if point.beat != record.beat {
                    return Err(invalid("recorded boundary identity changes beat"));
                }
                return Ok(Arc::clone(point));
            }
            Err(index) => index,
        };
        if self.points.len() >= 1_000_000 {
            return Err(invalid("too many recorded musical boundaries"));
        }
        self.points.try_insert_with(index, &self.memory, || {
            Deadline::new(record, Arc::clone(&self.clock), 0, &self.memory)
        })?;
        Ok(Arc::clone(&self.points[index]))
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
        let mut additions = Self::new(Arc::clone(&self.clock), &self.memory);
        for update in &updates {
            update.deadline.validate()?;
            match self
                .points
                .binary_search_by_key(&update.deadline.id, |point| point.id)
            {
                Ok(index) => {
                    if self.points[index].beat != update.deadline.beat {
                        return Err(invalid("recorded boundary identity changes beat"));
                    }
                }
                Err(_) => {
                    additions.point(update.deadline.clone())?;
                }
            }
        }
        if self.points.len() + additions.points.len() > 1_000_000 {
            return Err(invalid("too many recorded musical boundaries"));
        }
        let points = DspBuffer::try_from_fn(updates.len(), &self.memory, |index| {
            let update = &updates[index];
            let point = self
                .points
                .binary_search_by_key(&update.deadline.id, |point| point.id)
                .map(|index| &self.points[index])
                .unwrap_or_else(|_| {
                    &additions.points[additions
                        .points
                        .binary_search_by_key(&update.deadline.id, |point| point.id)
                        .expect("prepared deadline")]
                });
            Ok((Arc::clone(point), update.sample))
        })?;
        self.points
            .prepare_insert(self.points.len(), additions.points.len(), &self.memory)?
            .commit(additions.points.iter().cloned());
        self.points.sort_unstable_by_key(|point| point.id);
        Ok(DeadlineUpdate(points))
    }
}

#[cfg(test)]
#[path = "../../tests/clock/deadline_memory.rs"]
mod memory_tests;
