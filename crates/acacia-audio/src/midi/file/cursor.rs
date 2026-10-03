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
