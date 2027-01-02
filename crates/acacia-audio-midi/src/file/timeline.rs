use super::*;
#[cfg(feature = "test-support")]
pub mod recording;
#[cfg(not(feature = "test-support"))]
pub(crate) mod recording;

#[derive(Debug, Clone, Copy)]
struct Position {
    sample: u64,
    track: u16,
    event: u32,
}

#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct MidiFileTimedEvent<'a> {
    pub sample: u64,
    pub track: u16,
    pub event: &'a MidiFileEvent,
}

/// The length of a timeline and what it was built for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct MidiFileTimelineInfo {
    pub duration_frames: u64,
    pub sample_rate: u32,
    pub event_count: u32,
    pub sequence: u16,
}

/// Immutable file data is shared with the source file. Building the sample
/// timeline allocates only event positions, outside the audio callback.
#[derive(Debug, Clone)]
pub struct MidiFileTimeline {
    file: MidiFile,
    sample_rate: u32,
    sequence: u16,
    positions: Arc<Storage<Position>>,
}

impl MidiFileTimeline {
    pub fn info(&self) -> MidiFileTimelineInfo {
        MidiFileTimelineInfo {
            duration_frames: self.duration_frames(),
            sample_rate: self.sample_rate,
            event_count: self.event_count() as u32,
            sequence: self.sequence,
        }
    }

    /// An event in playing order.
    pub fn get_event(&self, index: u32) -> Result<MidiFileTimedEvent<'_>, AudioError> {
        self.timed_event(index as usize)
            .ok_or_else(|| invalid("event index is outside the timeline"))
    }

    pub(crate) fn timed_event(&self, index: usize) -> Option<MidiFileTimedEvent<'_>> {
        self.positions.get(index).map(|position| self.at(*position))
    }

    pub(crate) fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub(crate) fn duration_frames(&self) -> u64 {
        self.positions.last().map_or(0, |event| event.sample)
    }

    pub(crate) fn event_count(&self) -> usize {
        self.positions.len()
    }

    pub(crate) fn events(&self) -> impl ExactSizeIterator<Item = MidiFileTimedEvent<'_>> {
        self.positions.iter().map(|position| self.at(*position))
    }

    pub(super) fn first_at(&self, frame: u64) -> usize {
        self.positions.partition_point(|position| position.sample < frame)
    }

    fn at(&self, position: Position) -> MidiFileTimedEvent<'_> {
        MidiFileTimedEvent {
            sample: position.sample,
            track: position.track,
            event: &self.file.tracks[usize::from(position.track)].events[position.event as usize],
        }
    }
}

pub(super) fn build(file: &MidiFile, sequence: u16, sample_rate: u32) -> Result<MidiFileTimeline, AudioError> {
    if sample_rate == 0 || sequence >= file.info().sequence_count {
        return Err(invalid("invalid timeline sequence or zero sample rate"));
    }
    let independent = file.format == MidiFileFormat::IndependentSequences;
    let count = file
        .tracks
        .iter()
        .enumerate()
        .filter(|(track, _)| !independent || *track == usize::from(sequence))
        .map(|(_, track)| track.events.len())
        .sum::<usize>();
    let reservation = file
        .tracks
        .reservation
        .reserve_additional(arc_storage_bytes::<Storage<Position>>() as u64 + (count * size_of::<Position>()) as u64)?;
    let mut positions = Vec::with_capacity(count);
    for (track, data) in file.tracks.iter().enumerate() {
        if independent && track != usize::from(sequence) {
            continue;
        }
        positions.extend(data.events.iter().enumerate().map(|(index, _)| Position {
            sample: 0,
            track: track as u16,
            event: index as u32,
        }));
    }
    let event = |position: &Position| &file.tracks[usize::from(position.track)].events[position.event as usize];
    positions.sort_unstable_by_key(|position| (event(position).tick, position.track, position.event));
    let (mut numerator_per_tick, denominator) = match file.division {
        MidiFileDivision::TicksPerQuarter(ticks) => (500_000u128, u128::from(ticks) * 1_000_000),
        MidiFileDivision::TimeCode {
            frame_rate,
            ticks_per_frame,
        } => {
            let (numerator, frames) = match frame_rate {
                MidiFrameRate::Fps24 => (1, 24),
                MidiFrameRate::Fps25 => (1, 25),
                MidiFrameRate::DropFrame30 => (1001, 30_000),
                MidiFrameRate::Fps30 => (1, 30),
            };
            (numerator, frames * u128::from(ticks_per_frame))
        }
    };
    let mut numerator = 0u128;
    let mut last_tick = 0;
    for position in &mut positions {
        let event = event(position);
        numerator += u128::from(event.tick - last_tick) * numerator_per_tick;
        let frames = numerator * u128::from(sample_rate) / denominator;
        position.sample = u64::try_from(frames).map_err(|_| invalid("timeline exceeds the DSP sample range"))?;
        last_tick = event.tick;
        if matches!(file.division, MidiFileDivision::TicksPerQuarter(_))
            && (independent || position.track == 0)
            && let MidiFileEventKind::Meta { kind: 0x51, data } = &event.kind
        {
            numerator_per_tick = u128::from(u32::from_be_bytes([0, data[0], data[1], data[2]]));
        }
    }
    Ok(MidiFileTimeline {
        file: file.clone(),
        sample_rate,
        sequence,
        positions: Arc::new(Storage {
            values: positions,
            reservation,
        }),
    })
}
