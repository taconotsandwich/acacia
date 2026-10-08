use super::*;

pub(in crate::midi) struct Cursor {
    pub timeline: MidiFileTimeline,
    pub offset: u64,
    pub iteration: u64,
    pub looping: bool,
    next: usize,
}

#[derive(Clone, Copy)]
pub(in crate::midi) struct Due {
    pub index: usize,
    pub iteration: u64,
    /// Sample offset from the latest seek/start anchor.
    pub offset: u64,
}

impl Cursor {
    pub(crate) fn recorded(
        &self,
    ) -> RecordedCursor<super::timeline::recording::BorrowedTimeline<'_>> {
        RecordedCursor {
            timeline: super::timeline::recording::BorrowedTimeline::capture(&self.timeline),
            offset: self.offset,
            iteration: self.iteration,
            looping: self.looping,
            next: self.next,
        }
    }
    pub fn new(timeline: MidiFileTimeline) -> Self {
        Self {
            timeline,
            offset: 0,
            iteration: 0,
            looping: false,
            next: 0,
        }
    }

    pub fn finished(&self) -> bool {
        !self.looping && self.next == self.timeline.event_count()
    }

    pub fn seek(&mut self, frame: u64) -> Result<(), AudioError> {
        if frame > self.timeline.duration_frames() {
            return Err(invalid("seek exceeds the file duration"));
        }
        self.next = self.timeline.first_at(frame);
        self.offset = frame;
        self.iteration = 0;
        Ok(())
    }

    pub fn peek(&self) -> Result<Option<Due>, AudioError> {
        let (index, iteration) = if self.next == self.timeline.event_count() {
            if !self.looping {
                return Ok(None);
            }
            (
                0,
                self.iteration
                    .checked_add(1)
                    .ok_or_else(|| invalid("loop count overflow"))?,
            )
        } else {
            (self.next, self.iteration)
        };
        let event = self
            .timeline
            .event(index)
            .expect("file has an end-of-track event");
        let offset = u128::from(iteration) * u128::from(self.timeline.duration_frames())
            + u128::from(event.sample)
            - u128::from(self.offset);
        Ok(Some(Due {
            index,
            iteration,
            offset: u64::try_from(offset)
                .map_err(|_| invalid("loop duration exceeds the DSP sample range"))?,
        }))
    }

    pub fn accept(&mut self, due: Due) {
        self.next = due.index + 1;
        self.iteration = due.iteration;
    }

    pub fn position(&self, elapsed: u64) -> u64 {
        let frame = u128::from(elapsed) + u128::from(self.offset);
        let length = self.timeline.duration_frames();
        if self.looping {
            (frame % u128::from(length)) as u64
        } else {
            frame
                .saturating_sub(u128::from(self.iteration) * u128::from(length))
                .min(u128::from(length)) as u64
        }
    }

    pub fn set_looping(&mut self, looping: bool) -> Result<(), AudioError> {
        if looping && (self.timeline.duration_frames() == 0 || self.finished()) {
            return Err(invalid(
                "looping requires positive duration and an unfinished cursor; seek before restarting",
            ));
        }
        self.looping = looping;
        Ok(())
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct RecordedCursor<T = super::timeline::recording::RecordedTimeline> {
    timeline: T,
    offset: u64,
    iteration: u64,
    looping: bool,
    next: usize,
}

impl RecordedCursor {
    pub(crate) fn prepare(
        self,
        elapsed: u64,
        keyed_off: bool,
        memory: &AudioMemory,
    ) -> Result<Cursor, AudioError> {
        let timeline = self.timeline.prepare(memory)?;
        if self.next > timeline.event_count()
            || self.offset > timeline.duration_frames()
            || (self.looping && timeline.duration_frames() == 0)
        {
            return Err(invalid("invalid recorded MIDI cursor"));
        }
        let cursor = Cursor {
            timeline,
            offset: self.offset,
            iteration: self.iteration,
            looping: self.looping,
            next: self.next,
        };
        // Samplers anchor at zero; file seeks prepare a chased sampler.
        if cursor.offset != 0 {
            return Err(invalid("recorded sampler cursor must have a zero anchor"));
        }
        let previous = cursor.next.checked_sub(1).map(|index| {
            u128::from(cursor.iteration) * u128::from(cursor.timeline.duration_frames())
                + u128::from(
                    cursor
                        .timeline
                        .event(index)
                        .expect("validated cursor")
                        .sample,
                )
        });
        if (cursor.next == 0 && cursor.iteration != 0)
            || previous.is_some_and(|sample| {
                sample > u128::from(elapsed)
                    || (sample == u128::from(elapsed) && elapsed != u64::MAX)
            })
            || (!keyed_off
                && cursor
                    .peek()
                    .ok()
                    .flatten()
                    .is_some_and(|due| due.offset < elapsed))
        {
            return Err(invalid(
                "recorded MIDI cursor disagrees with elapsed frames",
            ));
        }
        Ok(cursor)
    }
}
