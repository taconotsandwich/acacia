use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use super::{AudioCaptureFormat, wav_error};
use crate::{AudioError, SpeakerLayout};

pub(super) fn create(
    path: &Path,
    layout: &SpeakerLayout,
    rate: u32,
    format: AudioCaptureFormat,
) -> Result<(hound::WavWriter<BufWriter<File>>, Vec<usize>), AudioError> {
    let channels = layout.channels() as u16;
    let (bits, encoding) = match format {
        AudioCaptureFormat::Int16 => (16u16, 1u32),
        AudioCaptureFormat::Float32 => (32, 3),
    };
    let block_align = channels * (bits / 8);
    let byte_rate = rate
        .checked_mul(u32::from(block_align))
        .filter(|_| rate > 0)
        .ok_or(AudioError::InvalidParameter {
            name: "sample_rate",
            reason: "must fit the WAVE byte rate",
        })?;
    let mut order: Vec<usize> = (0..usize::from(channels)).collect();
    let mask = layout.speakers().map_or(0u32, |speakers| {
        order.sort_unstable_by_key(|index| speakers[*index] as u8);
        speakers
            .iter()
            .fold(0, |mask, speaker| mask | (1 << *speaker as u8))
    });

    // Hound cannot select a channel mask. Supply an empty extensible header,
    // then use its append writer for sample encoding and RIFF size updates.
    let mut header = [0u8; 68];
    header[..4].copy_from_slice(b"RIFF");
    header[4..8].copy_from_slice(&60u32.to_le_bytes());
    header[8..16].copy_from_slice(b"WAVEfmt ");
    header[16..20].copy_from_slice(&40u32.to_le_bytes());
    header[20..22].copy_from_slice(&0xfffeu16.to_le_bytes());
    header[22..24].copy_from_slice(&channels.to_le_bytes());
    header[24..28].copy_from_slice(&rate.to_le_bytes());
    header[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    header[32..34].copy_from_slice(&block_align.to_le_bytes());
    header[34..36].copy_from_slice(&bits.to_le_bytes());
    header[36..38].copy_from_slice(&22u16.to_le_bytes());
    header[38..40].copy_from_slice(&bits.to_le_bytes());
    header[40..44].copy_from_slice(&mask.to_le_bytes());
    header[44..48].copy_from_slice(&encoding.to_le_bytes());
    header[48..60].copy_from_slice(&[0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]);
    header[60..64].copy_from_slice(b"data");
    File::create(path)?.write_all(&header)?;
    Ok((hound::WavWriter::append(path).map_err(wav_error)?, order))
}
