use super::*;

mod articulation;
mod instrument;
mod riff;
mod wave;
use riff::{Chunks, required, set_once, u16_at, u32_at};

pub(super) fn parse(bytes: &[u8], options: MidiBankOptions) -> Result<MidiSampleBank, AudioError> {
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
    let cues: Vec<_> = cue_bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|value| u32::from_le_bytes(*value))
        .collect();
    let waves = wave::read_pool(required(pool)?, options)?;
    for cue in &cues {
        if waves.binary_search_by_key(cue, |wave| wave.offset).is_err() {
            return Err(invalid("DLS pool cue does not point to a wave boundary"));
        }
    }
    let instruments = instrument::read(required(instruments)?, count, &cues, &waves, options)?;
    MidiSampleBank::new(
        waves.into_iter().map(|wave| wave.clip).collect(),
        instruments,
        options,
    )
}

fn unsupported(reason: &'static str) -> AudioError {
    AudioError::UnsupportedFormat(reason.into())
}
