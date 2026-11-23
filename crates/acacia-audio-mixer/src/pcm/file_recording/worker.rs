use acacia_audio_core::memory::AudioMemoryInternal;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::PoisonError;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::{AudioFileRecordingEvent as Event, AudioFileRecordingOptions, Shared};
use crate::mixer::capture::{wave, write_samples};
use crate::{AudioPcmFormat, AudioPcmSubscription};
use acacia_audio_core::AudioError;

const CHUNK_FRAMES: usize = 4096;
const JOURNAL_BUFFER: usize = 8192;

pub(super) struct Prepared {
    writer: wave::Writer,
    journal: BufWriter<File>,
    samples: Vec<f32>,
    order: Vec<usize>,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl Prepared {
    pub(super) fn new(
        path: &Path,
        format: AudioPcmFormat,
        options: AudioFileRecordingOptions,
        memory: Option<&acacia_audio_core::AudioMemory>,
    ) -> Result<Self, AudioError> {
        let channels = usize::from(format.channels);
        let layout = acacia_audio_core::SpeakerLayout::for_channels(format.channels)?;
        wave::byte_rate(&layout, format.sample_rate, options.format)?;
        let bytes = channels * (CHUNK_FRAMES * size_of::<f32>() + size_of::<usize>())
            + wave::BUFFER_BYTES
            + JOURNAL_BUFFER;
        let mut reservation = memory
            .map(|memory| {
                memory.reserve(
                    acacia_audio_core::AudioMemoryCategory::Recording,
                    bytes as u64,
                )
            })
            .transpose()?;
        let timing_path = super::AudioFileRecording::timing_path(path);
        let journal = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&timing_path)?;
        let created = wave::create_new(
            path,
            &layout,
            format.sample_rate,
            options.format,
            reservation
                .as_mut()
                .map(|r| r.split(wave::BUFFER_BYTES as u64)),
        );
        let (writer, order) = match created {
            Ok(value) => value,
            Err(error) => {
                drop(journal);
                let _ = std::fs::remove_file(timing_path);
                return Err(error);
            }
        };
        let mut prepared = Self {
            writer,
            journal: BufWriter::with_capacity(JOURNAL_BUFFER, journal),
            samples: vec![0.0; CHUNK_FRAMES * channels],
            order,
            _reservation: reservation,
        };
        prepared.event(&Event::Header {
            format,
            max_frames: options.max_frames,
        })?;
        prepared.checkpoint().map_err(AudioError::Io)?;
        Ok(prepared)
    }

    fn event(&mut self, event: &Event) -> std::io::Result<()> {
        serde_json::to_writer(&mut self.journal, event)?;
        self.journal.write_all(b"\n")
    }

    fn checkpoint(&mut self) -> std::io::Result<()> {
        // Publish audio before its timing records. A recovery reader may trust
        // only whole journal spans whose end is within the WAV frame count.
        self.writer.flush().map_err(std::io::Error::other)?;
        self.journal.flush()?;
        self.journal.get_ref().sync_data()
    }

    pub(super) fn run(
        mut self,
        mut subscription: AudioPcmSubscription,
        options: AudioFileRecordingOptions,
        shared: &Shared,
    ) {
        let mut status = shared
            .status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let mut next_frame = None;
        let mut cutoff = None;
        let mut checkpoint = Instant::now();
        let result: std::io::Result<()> = (|| {
            loop {
                let queued = subscription.status();
                status.queue_dropped_frames = queued.dropped_frames;
                if shared.stop.load(Ordering::Acquire) || queued.finished {
                    cutoff.get_or_insert(queued.available_frames);
                }
                if cutoff == Some(0) {
                    break;
                }
                let remaining = options.max_frames - status.frames;
                if remaining == 0 {
                    status.limit_reached = true;
                    break;
                }
                let requested = remaining.min(CHUNK_FRAMES as u64) as usize;
                let requested = cutoff.map_or(requested, |frames| frames.min(requested));
                let mut read = subscription
                    .read(&mut self.samples[..requested * self.order.len()])
                    .map_err(std::io::Error::other)?;
                if read.frames == 0 {
                    if checkpoint.elapsed() >= Duration::from_secs(1) {
                        self.checkpoint()?;
                        checkpoint = Instant::now();
                    }
                    std::thread::park_timeout(Duration::from_millis(5));
                    continue;
                }
                if let Some(next) = next_frame {
                    read.dropped_frames = read
                        .dropped_frames
                        .max(read.source_frame.saturating_sub(next));
                    read.discontinuous |= read.source_frame != next;
                }
                write_samples(
                    &mut self.writer,
                    &self.samples[..read.frames * self.order.len()],
                    options.format,
                    &self.order,
                )
                .map_err(std::io::Error::other)?;
                self.event(&Event::Frames {
                    file_frame: status.frames,
                    read,
                })?;
                status.frames += read.frames as u64;
                status.dropped_frames = status.dropped_frames.saturating_add(read.dropped_frames);
                status.discontinuities += u64::from(read.discontinuous || read.dropped_frames != 0);
                next_frame = Some(read.source_frame.saturating_add(read.frames as u64));
                if let Some(cutoff) = &mut cutoff {
                    *cutoff -= read.frames;
                }
                *shared.status.lock().unwrap_or_else(PoisonError::into_inner) = status.clone();
                if checkpoint.elapsed() >= Duration::from_secs(1) {
                    self.checkpoint()?;
                    checkpoint = Instant::now();
                }
            }
            Ok(())
        })();
        subscription.stop();
        status.queue_dropped_frames = subscription.status().dropped_frames;
        status.limit_reached = status.frames == options.max_frames;
        // Always attempt to close the WAV, including after a journal/write error.
        let closed = self.writer.finalize().map_err(std::io::Error::other);
        status.error = result.and(closed).err().map(|error| error.to_string());
        status.finished = true;
        let final_record = (|| -> std::io::Result<()> {
            serde_json::to_writer(
                &mut self.journal,
                &Event::Finished {
                    status: status.clone(),
                },
            )?;
            self.journal.write_all(b"\n")?;
            self.journal.flush()?;
            self.journal.get_ref().sync_data()
        })();
        if let Err(error) = final_record {
            status.error.get_or_insert_with(|| error.to_string());
        }
        *shared.status.lock().unwrap_or_else(PoisonError::into_inner) = status;
        #[cfg(test)]
        shared.finished.notify_all();
    }
}

#[cfg(test)]
#[path = "../../tests/file_recording_worker.rs"]
mod tests;
