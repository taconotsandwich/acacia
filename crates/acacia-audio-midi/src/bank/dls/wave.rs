use super::*;
use acacia_audio_codec::AudioDecoder;
use acacia_audio_codec::stream::buffered::decode_buffered;
use acacia_audio_codec::stream::source::StreamSource;
use acacia_audio_codec::stream::wav::WavDecoder;
use acacia_audio_core::AudioClipMetadataInternal;
test_access! {

pub(super) struct Wave {
    pub offset: u32,
    pub clip: AudioClip,
    pub options: MidiSampleOptions,
}
}
test_access! {


pub(super) fn count(bytes: &[u8], limits: MidiBankOptions) -> Result<usize, AudioError> {
    let mut count = 0usize;
    for chunk in Chunks::new(bytes) {
        if let Some((b"wave", _)) = chunk?.list()? {
            count += 1;
            if count > limits.max_samples as usize {
                return Err(invalid("DLS sample count budget exceeded"));
            }
        }
    }
    if count == 0 {
        return Err(invalid("DLS wave pool is empty"));
    }
    Ok(count)
}
}

pub(super) fn read_pool(
    memory: &AudioMemory,
    bytes: &[u8],
    count: usize,
    limits: MidiBankOptions,
) -> Result<DspBuffer<Wave>, AudioError> {
    let mut chunks = Chunks::new(bytes);
    let mut decoded = 0u64;
    DspBuffer::try_from_fn(count, memory, |_| {
        loop {
            let chunk = chunks
                .next()
                .transpose()?
                .ok_or_else(|| invalid("DLS wave pool ended early"))?;
            if let Some((b"wave", data)) = chunk.list()? {
                return read(memory, data, chunk.offset as u32, &mut decoded, limits);
            }
        }
    })
}

fn read(
    memory: &AudioMemory,
    bytes: &[u8],
    offset: u32,
    decoded: &mut u64,
    limits: MidiBankOptions,
) -> Result<Wave, AudioError> {
    let (mut format, mut pcm, mut sample_options) = (None, None, None);
    for chunk in Chunks::new(bytes) {
        let chunk = chunk?;
        match chunk.kind {
            b"fmt " => set_once(&mut format, chunk.data)?,
            b"data" => set_once(&mut pcm, chunk.data)?,
            b"wsmp" => set_once(&mut sample_options, chunk.data)?,
            _ => {}
        }
    }
    let format = required(format)?;
    let pcm = required(pcm)?;
    if u16_at(format, 0)? != 1 || u16_at(format, 2)? != 1 || ![8, 16].contains(&u16_at(format, 14)?)
    {
        return Err(unsupported(
            "DLS Level 1 samples require 8- or 16-bit mono PCM",
        ));
    }
    let width = usize::from(u16_at(format, 14)? / 8);
    if pcm.is_empty() || pcm.len() % width != 0 {
        return Err(invalid("DLS PCM is empty or has an incomplete frame"));
    }
    let frames = (pcm.len() / width) as u64;
    let retained = frames
        .checked_mul(4)
        .and_then(|size| decoded.checked_add(size))
        .filter(|size| *size <= u64::from(limits.max_decoded_bytes))
        .ok_or_else(|| invalid("DLS decoded PCM budget exceeded"))?;
    let options = sample_options
        .map(read_options)
        .transpose()?
        .unwrap_or_default();
    options.validate(frames)?;
    // Repackage only the WAV chunks needed by the shared decoder; DLS chunks
    // may arrive in any order, while the WAV reader expects fmt before data.
    let encoded_length = 12 + 8 + format.len() + format.len() % 2 + 8 + pcm.len() + pcm.len() % 2;
    let _encoded_storage = memory.reserve(
        AudioMemoryCategory::Dsp,
        2 * encoded_length as u64
            + size_of::<[usize; 2]>() as u64
            + size_of::<std::io::Cursor<Arc<[u8]>>>() as u64,
    )?;
    let mut encoded = Vec::with_capacity(encoded_length);
    encoded.extend_from_slice(b"RIFF\0\0\0\0WAVE");
    for (kind, data) in [(b"fmt ", format), (b"data", pcm)] {
        encoded.extend_from_slice(kind);
        encoded.extend_from_slice(&(data.len() as u32).to_le_bytes());
        encoded.extend_from_slice(data);
        if data.len() % 2 != 0 {
            encoded.push(0);
        }
    }
    let size = (encoded.len() - 8) as u32;
    encoded[4..8].copy_from_slice(&size.to_le_bytes());
    let mut decoder = WavDecoder::from_source(StreamSource::Bytes(encoded.into()))?;
    if decoder.total_frames() != Some(frames) {
        return Err(invalid("DLS sample frame count changed during decoding"));
    }
    let clip = memory.allocate_clip(
        acacia_audio_codec::stream::buffered::working_bytes(frames, 1)?,
        None,
        || {
            decode_buffered(
                &mut decoder,
                Some(frames),
                acacia_audio_core::AudioClipMetadata::prepared_default(memory)?,
            )
        },
    )?;
    *decoded = retained;
    Ok(Wave {
        offset,
        clip,
        options,
    })
}

pub(super) fn read_options(bytes: &[u8]) -> Result<MidiSampleOptions, AudioError> {
    let header = u32_at(bytes, 0)? as usize;
    if header < 20 || header > bytes.len() {
        return Err(invalid("DLS sample header is truncated"));
    }
    let root_key = u8::try_from(u16_at(bytes, 4)?)
        .map_err(|_| invalid("DLS unity note exceeds MIDI range"))?;
    let fine_tune_cents = f32::from(u16_at(bytes, 6)? as i16);
    let gain_db = (u32_at(bytes, 8)? as i32) as f32 / 655_360.0;
    let count = u32_at(bytes, 16)?;
    let loop_region = match count {
        0 => None,
        1 => {
            let size = u32_at(bytes, header)? as usize;
            if size < 16 || header.checked_add(size).is_none_or(|end| end > bytes.len()) {
                return Err(invalid("DLS loop structure is truncated"));
            }
            if u32_at(bytes, header + 4)? != 0 {
                return Err(unsupported("DLS loop type is not forward"));
            }
            Some(MidiSampleLoop {
                start_frame: u64::from(u32_at(bytes, header + 8)?),
                length_frames: u64::from(u32_at(bytes, header + 12)?),
            })
        }
        _ => {
            return Err(unsupported(
                "DLS samples with multiple loops are unsupported",
            ));
        }
    };
    Ok(MidiSampleOptions {
        root_key,
        fine_tune_cents,
        gain_db,
        loop_region,
    })
}
