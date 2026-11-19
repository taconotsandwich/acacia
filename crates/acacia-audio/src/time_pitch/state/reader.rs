use super::*;
use crate::dsp::snapshot::Reader;

pub(crate) struct Snapshot<'a> {
    bytes: &'a [u8],
    input_frames: u64,
    first_position: f64,
}

impl Snapshot<'_> {
    pub(crate) fn input_frames(&self) -> u64 {
        self.input_frames
    }

    pub(crate) fn retains_source_positions_since(&self, first: u64) -> bool {
        self.first_position >= first as f64
    }
}

impl TimePitchProcessor {
    pub(crate) fn read_snapshot<'a>(
        &mut self,
        reader: &mut Reader<'a>,
    ) -> Result<Snapshot<'a>, DspSnapshotError> {
        let start = reader.remaining();
        let (input_frames, first_position) = self.read_history(reader, false)?;
        Ok(Snapshot {
            bytes: &start[..start.len() - reader.remaining().len()],
            input_frames,
            first_position,
        })
    }

    pub(crate) fn restore_snapshot(&mut self, saved: Snapshot<'_>) {
        let mut reader = Reader::from_bytes(saved.bytes);
        self.read_history(&mut reader, true)
            .expect("validated processor history uses the same prepared storage");
        reader
            .finish()
            .expect("validated processor history is complete");
    }

    fn read_history(
        &mut self,
        reader: &mut Reader<'_>,
        apply: bool,
    ) -> Result<(u64, f64), DspSnapshotError> {
        if reader.read::<u32>()? != FORMAT {
            return Err(DspSnapshotError::InvalidState);
        }
        let channels: usize = reader.read()?;
        let rate: u32 = reader.read()?;
        let window: usize = reader.read()?;
        let hop: usize = reader.read()?;
        if channels != self.channels
            || rate != self.sample_rate
            || window != self.window
            || hop != self.hop
        {
            return Err(DspSnapshotError::InvalidState);
        }
        if reader.read::<usize>()? != channels {
            return Err(DspSnapshotError::InvalidState);
        }
        for destination in &mut self.vocoders {
            destination.read_state(reader, apply)?;
        }
        if reader.read::<usize>()? != channels {
            return Err(DspSnapshotError::InvalidState);
        }
        for destination in &mut self.windows {
            let saved = reader.samples(window)?;
            if apply {
                saved.copy_to(destination);
            }
        }
        let filled: usize = reader.read()?;
        let input_frames: u64 = reader.read()?;
        let stretched = reader
            .bounded_sequence(self.stretched.capacity(), |_, value: f32| value.is_finite())?;
        let synthesis_end: f64 = reader.read()?;
        let output_fraction: f64 = reader.read()?;
        let valid_position = |position: SourcePosition| {
            position.frame.is_finite()
                && (0.0..=input_frames as f64).contains(&position.frame)
                && (MIN_RATE..=MAX_RATE).contains(&position.step)
        };
        let mut first_position = input_frames as f64;
        let mut pending_frames = Some(0usize);
        let segments =
            reader.bounded_sequence(self.segments.capacity(), |_, segment: Segment| {
                first_position = first_position.min(segment.source.frame);
                pending_frames = pending_frames.and_then(|count| count.checked_add(segment.frames));
                segment.position.is_finite()
                    && (0.0..=synthesis_end).contains(&segment.position)
                    && (1..=hop * 4 + 1).contains(&segment.frames)
                    && (MIN_RATE..=MAX_RATE).contains(&segment.pitch)
                    && valid_position(segment.source)
            })?;
        let output =
            reader.bounded_sequence(self.output.capacity(), |_, value: f32| value.is_finite())?;
        let positions =
            reader.bounded_sequence(self.positions.capacity(), |_, position: SourcePosition| {
                first_position = first_position.min(position.frame);
                valid_position(position)
            })?;
        let expected_filled = if input_frames < window as u64 {
            input_frames as usize
        } else {
            window - hop + ((input_frames - window as u64) % hop as u64) as usize
        };
        if input_frames > 1 << 53
            || filled != expected_filled
            || stretched.len() < MAX_FILTER_LOOKAHEAD * channels
            || !stretched.len().is_multiple_of(channels)
            || output.len() != positions.len() * channels
            || !synthesis_end.is_finite()
            || synthesis_end < 0.0
            || synthesis_end > (stretched.len() / channels + MAX_FILTER_LOOKAHEAD) as f64
            || !(0.0..1.0).contains(&output_fraction)
            || pending_frames.is_none_or(|frames| frames > MAX_FILTER_LOOKAHEAD * 4 + 2)
        {
            return Err(DspSnapshotError::InvalidState);
        }
        if apply {
            self.filled = filled;
            self.input_frames = input_frames;
            self.stretched.clear();
            self.stretched.extend(stretched.iter());
            self.synthesis_end = synthesis_end;
            self.output_fraction = output_fraction;
            self.segments.clear();
            self.segments.extend(segments.iter());
            self.output.clear();
            self.output.extend(output.iter());
            self.positions.clear();
            self.positions.extend(positions.iter());
        }
        Ok((input_frames, first_position))
    }
}
