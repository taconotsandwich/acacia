use super::*;
use acacia_audio_core::memory::AudioMemoryInternal;
use serde::{Deserialize, Serialize};
test_access! {

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct RecordedTimeline<T = Vec<MidiFileTrack>> {
    format: MidiFileFormat,
    division: MidiFileDivision,
    tracks: T,
    sequence: u16,
    sample_rate: u32,
}
}

test_access! {

pub(crate) type BorrowedTimeline<'a> = RecordedTimeline<&'a [MidiFileTrack]>;
}

impl<'a> BorrowedTimeline<'a> {
    test_access! {
        pub(crate) fn capture(timeline: &'a MidiFileTimeline) -> Self {
            Self {
                format: timeline.file.format,
                division: timeline.file.division,
                tracks: timeline.file.tracks(),
                sequence: timeline.sequence,
                sample_rate: timeline.sample_rate,
            }
        }
    }
}

// Feed a canonical SMF back through the existing parser so replay and import
// enforce exactly the same event, tempo and fragmented-SysEx rules.
impl RecordedTimeline {
    pub(crate) fn prepare(self, memory: &AudioMemory) -> Result<MidiFileTimeline, AudioError> {
        let mut size = Bytes {
            data: None,
            length: 0,
        };
        self.write(&mut size)?;
        let _storage = memory.reserve(AudioMemoryCategory::Dsp, size.length as u64)?;
        let mut bytes = Bytes {
            data: Some(Vec::with_capacity(size.length)),
            length: 0,
        };
        self.write(&mut bytes)?;
        MidiFile::parse(
            memory,
            bytes.data.as_ref().unwrap(),
            MidiFileOptions {
                max_tracks: u16::MAX,
                ..Default::default()
            },
        )?
        .timeline(self.sequence, self.sample_rate)
    }

    fn write(&self, bytes: &mut Bytes) -> Result<(), AudioError> {
        let count = u16::try_from(self.tracks.len())
            .map_err(|_| invalid("too many recorded MIDI tracks"))?;
        let division = match self.division {
            MidiFileDivision::TicksPerQuarter(value) if (1..=32767).contains(&value) => value,
            MidiFileDivision::TimeCode {
                frame_rate,
                ticks_per_frame,
            } if ticks_per_frame > 0 => {
                let fps: i8 = match frame_rate {
                    MidiFrameRate::Fps24 => -24,
                    MidiFrameRate::Fps25 => -25,
                    MidiFrameRate::DropFrame30 => -29,
                    MidiFrameRate::Fps30 => -30,
                };
                u16::from_be_bytes([fps as u8, ticks_per_frame])
            }
            _ => return Err(invalid("invalid recorded MIDI division")),
        };
        bytes.append(b"MThd\0\0\0\x06")?;
        let format: u16 = match self.format {
            MidiFileFormat::SingleTrack => 0,
            MidiFileFormat::SimultaneousTracks => 1,
            MidiFileFormat::IndependentSequences => 2,
        };
        bytes.append(&format.to_be_bytes())?;
        bytes.append(&count.to_be_bytes())?;
        bytes.append(&division.to_be_bytes())?;
        let mut events = 0usize;
        for track in &self.tracks {
            events = events
                .checked_add(track.events.len())
                .filter(|count| *count <= 1_048_576)
                .ok_or_else(|| invalid("recorded MIDI event budget exceeded"))?;
            bytes.append(b"MTrk\0\0\0\0")?;
            let start = bytes.length;
            let mut previous = 0u64;
            let mut running = None;
            for event in &track.events {
                let delta = event
                    .tick
                    .checked_sub(previous)
                    .ok_or_else(|| invalid("recorded MIDI ticks are not ordered"))?;
                bytes.variable(delta)?;
                previous = event.tick;
                match &event.kind {
                    MidiFileEventKind::Channel(message) => {
                        let data = message.as_bytes();
                        if !(0x80..=0xef).contains(&data[0]) {
                            return Err(invalid("recorded channel event has a system status"));
                        }
                        bytes.append(if running == Some(data[0]) {
                            &data[1..]
                        } else {
                            data
                        })?;
                        running = Some(data[0]);
                    }
                    MidiFileEventKind::SystemExclusive {
                        starts_message,
                        data,
                    } => {
                        running = None;
                        bytes.append(&[if *starts_message { 0xf0 } else { 0xf7 }])?;
                        bytes.variable(data.len() as u64)?;
                        bytes.append(data)?;
                    }
                    MidiFileEventKind::Meta { kind, data } => {
                        running = None;
                        bytes.append(&[0xff, *kind])?;
                        bytes.variable(data.len() as u64)?;
                        bytes.append(data)?;
                    }
                }
            }
            let size = (bytes.length - start) as u32;
            if let Some(data) = &mut bytes.data {
                data[start - 4..start].copy_from_slice(&size.to_be_bytes());
            }
        }
        Ok(())
    }
}

struct Bytes {
    data: Option<Vec<u8>>,
    length: usize,
}

impl Bytes {
    fn append(&mut self, data: &[u8]) -> Result<(), AudioError> {
        if data.len() > 67_108_864usize.saturating_sub(self.length) {
            return Err(invalid("recorded MIDI byte budget exceeded"));
        }
        if let Some(bytes) = &mut self.data {
            bytes.extend_from_slice(data);
        }
        self.length += data.len();
        Ok(())
    }

    fn variable(&mut self, value: u64) -> Result<(), AudioError> {
        if value > 0x0fff_ffff {
            return Err(invalid("recorded MIDI delta or length exceeds four bytes"));
        }
        let mut value = value as u32;
        let mut bytes = [0u8; 4];
        let mut index = 3;
        bytes[index] = (value & 127) as u8;
        value >>= 7;
        while value != 0 {
            index -= 1;
            bytes[index] = (value & 127) as u8 | 0x80;
            value >>= 7;
        }
        self.append(&bytes[index..])
    }
}
