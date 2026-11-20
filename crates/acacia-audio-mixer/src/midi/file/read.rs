use super::*;
use acacia_audio_core::memory::AudioMemoryInternal;

#[derive(Clone, Copy)]
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], AudioError> {
        let (bytes, remaining) = self
            .0
            .split_at_checked(count)
            .ok_or_else(|| invalid("truncated chunk or event"))?;
        self.0 = remaining;
        Ok(bytes)
    }

    fn byte(&mut self) -> Result<u8, AudioError> {
        Ok(self.take(1)?[0])
    }

    fn word(&mut self) -> Result<u16, AudioError> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }

    fn chunk(&mut self) -> Result<(&'a [u8], Reader<'a>), AudioError> {
        let kind = self.take(4)?;
        let size = u32::from_be_bytes(self.take(4)?.try_into().unwrap()) as usize;
        Ok((kind, Reader(self.take(size)?)))
    }

    fn variable(&mut self) -> Result<u32, AudioError> {
        let mut value = 0;
        for _ in 0..4 {
            let byte = self.byte()?;
            value = (value << 7) | u32::from(byte & 0x7f);
            if byte < 0x80 {
                return Ok(value);
            }
        }
        Err(invalid("variable-length integer exceeds four bytes"))
    }
}

pub(super) fn parse(
    memory: &AudioMemory,
    bytes: &[u8],
    options: MidiFileOptions,
) -> Result<MidiFile, AudioError> {
    options.validate()?;
    if bytes.len() > options.max_bytes as usize {
        return Err(invalid("file byte budget exceeded"));
    }
    let mut file = Reader(bytes);
    let (kind, mut header) = file.chunk()?;
    if kind != b"MThd" {
        return Err(invalid("expected a Standard MIDI File header"));
    }
    let format = match header.word()? {
        0 => MidiFileFormat::SingleTrack,
        1 => MidiFileFormat::SimultaneousTracks,
        2 => MidiFileFormat::IndependentSequences,
        _ => return Err(invalid("unsupported MIDI file format")),
    };
    let count = header.word()?;
    if count == 0 || count > options.max_tracks {
        return Err(invalid("track count is zero or exceeds its budget"));
    }
    if format == MidiFileFormat::SingleTrack && count != 1 {
        return Err(invalid("format zero requires exactly one track"));
    }
    let division = division(header.word()?)?;
    let mut retained = arc_storage_bytes::<Storage<MidiFileTrack>>() as u64
        + u64::from(count) * size_of::<MidiFileTrack>() as u64;
    let mut reservation = memory.reserve(AudioMemoryCategory::Dsp, retained)?;
    let mut tracks = Vec::with_capacity(usize::from(count));
    let mut remaining_events = options.max_events;
    while !file.0.is_empty() {
        let (kind, track) = file.chunk()?;
        if kind == b"MTrk" {
            if tracks.len() == usize::from(count) {
                return Err(invalid("more tracks than declared in the header"));
            }
            let mut count = 0usize;
            let mut payload = 0u64;
            walk_track(track, &mut remaining_events, |_, event| {
                count += 1;
                payload += event.bytes().len() as u64;
                Ok(())
            })?;
            retained += count as u64 * size_of::<MidiFileEvent>() as u64 + payload;
            reservation.grow_to(retained)?;
            let mut events = Vec::with_capacity(count);
            walk_track(track, &mut (count as u32), |tick, event| {
                events.push(MidiFileEvent {
                    tick,
                    kind: event.into_owned()?,
                });
                Ok(())
            })?;
            tracks.push(MidiFileTrack { events });
        }
    }
    if tracks.len() != usize::from(count) {
        return Err(invalid("fewer tracks than declared in the header"));
    }
    Ok(MidiFile {
        format,
        division,
        tracks: Arc::new(Storage {
            values: tracks,
            reservation,
        }),
    })
}

fn division(raw: u16) -> Result<MidiFileDivision, AudioError> {
    if raw == 0 {
        return Err(invalid("ticks per quarter must be nonzero"));
    }
    if raw & 0x8000 == 0 {
        return Ok(MidiFileDivision::TicksPerQuarter(raw));
    }
    let [rate, ticks_per_frame] = raw.to_be_bytes();
    let frame_rate = match rate as i8 {
        -24 => MidiFrameRate::Fps24,
        -25 => MidiFrameRate::Fps25,
        -29 => MidiFrameRate::DropFrame30,
        -30 => MidiFrameRate::Fps30,
        _ => return Err(invalid("invalid SMPTE frame rate")),
    };
    if ticks_per_frame == 0 {
        return Err(invalid("ticks per frame must be nonzero"));
    }
    Ok(MidiFileDivision::TimeCode {
        frame_rate,
        ticks_per_frame,
    })
}

fn walk_track(
    mut reader: Reader<'_>,
    budget: &mut u32,
    mut emit: impl FnMut(u64, Event<'_>) -> Result<(), AudioError>,
) -> Result<(), AudioError> {
    let mut tick = 0u64;
    let mut running = None;
    let mut sysex_pending = false;
    while !reader.0.is_empty() {
        *budget = budget
            .checked_sub(1)
            .ok_or_else(|| invalid("event count budget exceeded"))?;
        tick = tick
            .checked_add(u64::from(reader.variable()?))
            .ok_or_else(|| invalid("track tick count overflow"))?;
        let first = *reader
            .0
            .first()
            .ok_or_else(|| invalid("missing event after delta time"))?;
        let status = if first < 0x80 {
            running.ok_or_else(|| invalid("running status has no preceding channel event"))?
        } else {
            reader.byte()?
        };
        match status {
            0x80..=0xef => {
                if sysex_pending {
                    return Err(invalid("channel event interrupts fragmented SysEx"));
                }
                running = Some(status);
                let count = super::super::message::length(status).unwrap();
                let mut message = [status, 0, 0];
                message[1..count].copy_from_slice(reader.take(count - 1)?);
                super::super::message::validate(&message[..count])?;
                emit(tick, Event::Channel(&message[..count]))?;
            }
            0xf0 | 0xf7 => {
                running = None;
                let length = reader.variable()? as usize;
                let data = reader.take(length)?;
                if status == 0xf0 {
                    if sysex_pending {
                        return Err(invalid("new SysEx interrupts an unfinished message"));
                    }
                    sysex_pending = data.last() != Some(&0xf7);
                } else if sysex_pending {
                    sysex_pending = data.last() != Some(&0xf7);
                }
                emit(
                    tick,
                    Event::SystemExclusive {
                        starts_message: status == 0xf0,
                        data,
                    },
                )?;
            }
            0xff => {
                running = None;
                let kind = reader.byte()?;
                if kind >= 0x80 {
                    return Err(invalid("metadata type must be seven-bit"));
                }
                let length = reader.variable()? as usize;
                let data = reader.take(length)?;
                if kind == 0x51 && (data.len() < 3 || data[..3] == [0, 0, 0]) {
                    return Err(invalid("tempo requires three bytes and must be nonzero"));
                }
                if kind == 0x2f {
                    if sysex_pending || !reader.0.is_empty() {
                        return Err(invalid(
                            "end of track has unfinished SysEx or trailing events",
                        ));
                    }
                    emit(tick, Event::Meta { kind, data })?;
                    return Ok(());
                }
                emit(tick, Event::Meta { kind, data })?;
            }
            _ => return Err(invalid("system messages require an F7 escape event")),
        }
    }
    Err(invalid("track is missing its end-of-track event"))
}
test_access! {

enum Event<'a> {
    Channel(&'a [u8]),
    SystemExclusive {
        starts_message: bool,
        data: &'a [u8],
    },
    Meta {
        kind: u8,
        data: &'a [u8],
    },
}
}

impl Event<'_> {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Channel(data) | Self::SystemExclusive { data, .. } | Self::Meta { data, .. } => {
                data
            }
        }
    }

    fn into_owned(self) -> Result<MidiFileEventKind, AudioError> {
        Ok(match self {
            Self::Channel(data) => MidiFileEventKind::Channel(MidiMessage::new(data)?),
            Self::SystemExclusive {
                starts_message,
                data,
            } => MidiFileEventKind::SystemExclusive {
                starts_message,
                data: data.into(),
            },
            Self::Meta { kind, data } => MidiFileEventKind::Meta {
                kind,
                data: data.into(),
            },
        })
    }
}
