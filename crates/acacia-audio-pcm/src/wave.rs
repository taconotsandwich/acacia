use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::AudioCaptureFormat;
use acacia_audio_core::{AudioError, SpeakerLayout};

pub fn create(
    path: &Path,
    layout: &SpeakerLayout,
    rate: u32,
    format: AudioCaptureFormat,
    reservation: Option<acacia_audio_core::memory::MemoryReservation>,
) -> Result<(Writer, Vec<usize>), AudioError> {
    open(path, layout, rate, format, reservation, false)
}

pub(crate) fn create_new(
    path: &Path,
    layout: &SpeakerLayout,
    rate: u32,
    format: AudioCaptureFormat,
    reservation: Option<acacia_audio_core::memory::MemoryReservation>,
) -> Result<(Writer, Vec<usize>), AudioError> {
    open(path, layout, rate, format, reservation, true)
}

fn open(
    path: &Path,
    layout: &SpeakerLayout,
    rate: u32,
    format: AudioCaptureFormat,
    reservation: Option<acacia_audio_core::memory::MemoryReservation>,
    exclusive: bool,
) -> Result<(Writer, Vec<usize>), AudioError> {
    let channels = layout.channels() as u16;
    let (bits, encoding) = match format {
        AudioCaptureFormat::Int16 => (16u16, 1u32),
        AudioCaptureFormat::Float32 => (32, 3),
    };
    let block_align = channels * (bits / 8);
    let byte_rate = byte_rate(layout, rate, format)?;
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
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(!exclusive)
        .truncate(!exclusive)
        .create_new(exclusive)
        .open(path)?;
    file.write_all(&header)?;
    file.seek(SeekFrom::Start(0))?;
    let stream = Stream {
        writer: BufWriter::with_capacity(BUFFER_BYTES, file),
        sync: exclusive,
        _reservation: reservation,
    };
    Ok((
        hound::WavWriter::new_append(stream).map_err(wav_error)?,
        order,
    ))
}

pub const BUFFER_BYTES: usize = 8192;
pub type Writer = hound::WavWriter<Stream>;

pub fn byte_rate(
    layout: &SpeakerLayout,
    rate: u32,
    format: AudioCaptureFormat,
) -> Result<u32, AudioError> {
    let sample_bytes = match format {
        AudioCaptureFormat::Int16 => 2,
        AudioCaptureFormat::Float32 => 4,
    };
    rate.checked_mul(layout.channels() as u32 * sample_bytes)
        .filter(|_| rate > 0)
        .ok_or(AudioError::InvalidParameter {
            name: "sample_rate",
            reason: "must fit the WAVE byte rate",
        })
}

pub fn write_samples(
    writer: &mut Writer,
    samples: &[f32],
    format: AudioCaptureFormat,
    order: &[usize],
) -> hound::Result<()> {
    let mut samples = samples
        .chunks_exact(order.len())
        .flat_map(|frame| order.iter().map(move |index| frame[*index]));
    match format {
        AudioCaptureFormat::Float32 => samples.try_for_each(|sample| writer.write_sample(sample)),
        AudioCaptureFormat::Int16 => samples.try_for_each(|sample| {
            let scaled = (sample * 32_768.0).round().clamp(-32_768.0, 32_767.0);
            writer.write_sample(scaled as i16)
        }),
    }
}

pub fn wav_error(error: hound::Error) -> AudioError {
    match error {
        hound::Error::IoError(error) => AudioError::Io(error),
        other => AudioError::UnsupportedFormat(other.to_string()),
    }
}
pub struct Stream {
    writer: BufWriter<File>,
    sync: bool,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl Read for Stream {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        self.writer.flush()?;
        self.writer.get_mut().read(output)
    }
}

impl Write for Stream {
    fn write(&mut self, input: &[u8]) -> std::io::Result<usize> {
        self.writer.write(input)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.writer.flush()?;
        if self.sync {
            self.writer.get_ref().sync_data()?;
        }
        Ok(())
    }
}

impl Seek for Stream {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        self.writer.seek(position)
    }
}
