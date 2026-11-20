use super::*;

#[cfg(feature = "test-support")]
pub mod articulation;
#[cfg(not(feature = "test-support"))]
mod articulation;
#[cfg(feature = "test-support")]
pub mod instrument;
#[cfg(not(feature = "test-support"))]
mod instrument;
#[cfg(feature = "test-support")]
pub mod riff;
#[cfg(not(feature = "test-support"))]
mod riff;
#[cfg(feature = "test-support")]
pub mod wave;
#[cfg(not(feature = "test-support"))]
mod wave;
use riff::{Chunks, required, set_once, u16_at, u32_at};

pub(super) fn parse(
    memory: &AudioMemory,
    bytes: &[u8],
    options: MidiBankOptions,
) -> Result<MidiSampleBank, AudioError> {
    if bytes.len() > options.max_file_bytes as usize {
        return Err(invalid("DLS file byte budget exceeded"));
    }
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"DLS ") {
        return Err(invalid("expected a RIFF/DLS collection"));
    }
    let end = (u32_at(bytes, 4)? as usize)
        .checked_add(8)
        .ok_or_else(|| invalid("DLS length overflow"))?;
    if end != bytes.len() || end < 12 {
        return Err(invalid("DLS RIFF length does not match its payload"));
    }
    let (mut header, mut pool_table, mut pool, mut instruments) = (None, None, None, None);
    for chunk in Chunks::new(&bytes[12..]) {
        let chunk = chunk?;
        match chunk.kind {
            b"colh" => set_once(&mut header, chunk.data)?,
            b"ptbl" => set_once(&mut pool_table, chunk.data)?,
            _ => match chunk.list()? {
                Some((b"wvpl", data)) => set_once(&mut pool, data)?,
                Some((b"lins", data)) => set_once(&mut instruments, data)?,
                _ => {}
            },
        }
    }
    let count = u32_at(required(header)?, 0)?;
    if count == 0 || count > options.max_instruments {
        return Err(invalid(
            "DLS instrument count is empty or exceeds its budget",
        ));
    }
    let cue_bytes = riff::records(required(pool_table)?, 8, 4, 4, options.max_samples)?;
    let pool = required(pool)?;
    let wave_count = wave::count(pool, options)?;
    let retained = storage_bytes(wave_count, count as usize, 0, 0)?;
    let mut storage = Storage {
        reservation: memory.reserve(AudioMemoryCategory::Dsp, retained)?,
        bytes: retained,
    };
    let cue_words = cue_bytes.as_chunks::<4>().0;
    let cues = DspBuffer::try_from_fn(cue_words.len(), memory, |index| {
        Ok(u32::from_le_bytes(cue_words[index]))
    })?;
    let waves = wave::read_pool(memory, pool, wave_count, options)?;
    for cue in &cues {
        if waves.binary_search_by_key(cue, |wave| wave.offset).is_err() {
            return Err(invalid("DLS pool cue does not point to a wave boundary"));
        }
    }
    let instruments = instrument::read(
        required(instruments)?,
        count,
        &cues,
        &waves,
        options,
        &mut storage,
    )?;
    MidiSampleBank::prepared(
        memory,
        waves.iter().map(|wave| wave.clip.clone()).collect(),
        instruments,
        options,
        storage.reservation,
    )
}

fn unsupported(reason: &'static str) -> AudioError {
    AudioError::UnsupportedFormat(reason.into())
}
test_access! {

struct Storage {
    reservation: MemoryReservation,
    bytes: u64,
}
}

impl Storage {
    fn admit(&mut self, bytes: u64) -> Result<(), AudioError> {
        let next = self
            .bytes
            .checked_add(bytes)
            .ok_or_else(|| invalid("DLS metadata capacity overflow"))?;
        self.reservation.grow_to(next)?;
        self.bytes = next;
        Ok(())
    }
}
