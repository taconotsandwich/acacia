use super::{
    AudioClipMetadata, AudioCue, AudioError, AudioSampleLoop, MAX_ENTRIES, MAX_TEXT_BYTES,
};
use super::{chunks, decode_error, read_cues, read_loops, records, u32_at};

struct Text<'a> {
    id: u32,
    bytes: &'a [u8],
}

impl<'a> Text<'a> {
    fn read(data: &'a [u8]) -> Result<Self, AudioError> {
        let id = u32_at(data, 0)?;
        let bytes = &data[4..];
        let length = bytes
            .iter()
            .position(|byte| *byte == 0)
            .ok_or_else(|| decode_error("WAV cue text is not terminated"))?;
        Ok(Self {
            id,
            bytes: &bytes[..length],
        })
    }
}

pub(super) struct Plan<'a> {
    payload: &'a [u8],
    cues: usize,
    loops: usize,
    texts: [usize; 2],
    text_bytes: usize,
    decoded_text_bytes: usize,
    layout: Option<(u32, u16)>,
}

impl<'a> Plan<'a> {
    pub(super) fn inspect(bytes: &'a [u8]) -> Result<Self, AudioError> {
        if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
            return Err(decode_error("metadata source is not RIFF/WAVE"));
        }
        let end = 8usize
            .checked_add(u32_at(bytes, 4)? as usize)
            .ok_or_else(|| decode_error("WAV RIFF length overflow"))?;
        let payload = bytes
            .get(12..end)
            .ok_or_else(|| decode_error("WAV RIFF payload is truncated"))?;
        let mut plan = Self {
            payload,
            cues: 0,
            loops: 0,
            texts: [0; 2],
            text_bytes: 0,
            decoded_text_bytes: 0,
            layout: None,
        };
        let mut format_seen = false;
        chunks(payload, |kind, data| {
            match kind {
                b"fmt " => {
                    if format_seen {
                        return Err(decode_error("WAV format chunk is repeated"));
                    }
                    format_seen = true;
                    let format =
                        super::super::wav_format::WavFormat::parse(data, data.len() as u64)?;
                    plan.layout = (format.speaker_mask != 0)
                        .then_some((format.speaker_mask, format.channels));
                }
                b"cue " => {
                    let count = u32_at(data, 0)? as usize;
                    records(data, 4, count, plan.cues)?;
                    plan.cues += count;
                }
                b"smpl" => {
                    let count = u32_at(data, 28)? as usize;
                    records(data, 36, count, plan.loops)?;
                    plan.loops += count;
                }
                b"LIST" if data.get(..4) == Some(b"adtl") => {
                    chunks(&data[4..], |kind, data| {
                        let index = match kind {
                            b"labl" => 0,
                            b"note" => 1,
                            _ => return Ok(()),
                        };
                        let text = Text::read(data)?;
                        plan.text_bytes += text.bytes.len();
                        if plan.text_bytes > MAX_TEXT_BYTES || plan.texts[index] >= MAX_ENTRIES {
                            return Err(decode_error("WAV cue text exceeds metadata limits"));
                        }
                        plan.texts[index] += 1;
                        plan.decoded_text_bytes += decoded_length(text.bytes);
                        Ok(())
                    })?;
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(plan)
    }

    pub(super) fn working_bytes(&self) -> u64 {
        (crate::memory::arc_storage_bytes::<AudioClipMetadata>()
            + self.cues * size_of::<AudioCue>()
            + self.loops * size_of::<AudioSampleLoop>()
            + self.texts.iter().sum::<usize>() * size_of::<Text<'_>>()
            + self.decoded_text_bytes
            + self.layout.map_or(0, |(_, channels)| {
                usize::from(channels) * size_of::<crate::Speaker>()
            })) as u64
    }

    pub(super) fn build(self, frames: u64) -> Result<AudioClipMetadata, AudioError> {
        let mut metadata = AudioClipMetadata {
            speaker_layout: self
                .layout
                .map(|(mask, channels)| crate::SpeakerLayout::from_wave_mask(mask, channels))
                .transpose()?,
            cues: Vec::with_capacity(self.cues),
            loops: Vec::with_capacity(self.loops),
            ..Default::default()
        };
        let mut labels = Vec::with_capacity(self.texts[0]);
        let mut notes = Vec::with_capacity(self.texts[1]);
        chunks(self.payload, |kind, data| {
            match kind {
                b"cue " => read_cues(data, frames, &mut metadata.cues)?,
                b"smpl" => read_loops(data, frames, &mut metadata.loops)?,
                b"LIST" if data.get(..4) == Some(b"adtl") => {
                    chunks(&data[4..], |kind, data| {
                        match kind {
                            b"labl" => labels.push(Text::read(data)?),
                            b"note" => notes.push(Text::read(data)?),
                            _ => {}
                        }
                        Ok(())
                    })?;
                }
                _ => {}
            }
            Ok(())
        })?;
        metadata.cues.sort_unstable_by_key(|cue| cue.id);
        if metadata
            .cues
            .windows(2)
            .any(|pair| pair[0].id == pair[1].id)
        {
            return Err(decode_error("WAV cue identifiers are not unique"));
        }
        for values in [&mut labels, &mut notes] {
            values.sort_unstable_by_key(|text| text.id);
            if values.windows(2).any(|pair| pair[0].id == pair[1].id) {
                return Err(decode_error("WAV cue text has a duplicate identifier"));
            }
        }
        for cue in &mut metadata.cues {
            cue.label = text_for(&labels, cue.id);
            cue.note = text_for(&notes, cue.id);
        }
        metadata
            .cues
            .sort_unstable_by_key(|cue| (cue.frame, cue.id));
        Ok(metadata)
    }
}

fn decoded_length(bytes: &[u8]) -> usize {
    bytes
        .utf8_chunks()
        .map(|chunk| chunk.valid().len() + if chunk.invalid().is_empty() { 0 } else { 3 })
        .sum()
}

fn text_for(values: &[Text<'_>], id: u32) -> String {
    let Ok(index) = values.binary_search_by_key(&id, |text| text.id) else {
        return String::new();
    };
    let bytes = values[index].bytes;
    let mut output = String::with_capacity(decoded_length(bytes));
    for chunk in bytes.utf8_chunks() {
        output.push_str(chunk.valid());
        if !chunk.invalid().is_empty() {
            output.push('\u{fffd}');
        }
    }
    output
}
