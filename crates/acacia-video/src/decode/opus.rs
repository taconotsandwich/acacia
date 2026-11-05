//! Packet-at-a-time Opus decode for a streaming mixer voice.
//!
//! The worker keeps exactly three fixed PCM regions: the voice's 120 ms ring,
//! its equally sized audio-thread scratch, and this decoder's one maximum Opus
//! packet. At 48 kHz stereo that is 138,240 bytes. The ring is the audible
//! decode-ahead window; a partly accepted packet can extend decoded work by at
//! most another 120 ms, and no allocation grows with clip duration.

use std::sync::Arc;

#[cfg(test)]
use acacia_audio::STREAMING_VOICE_LATENCY_MS;
use acacia_audio::StreamingVoiceProducer;

use super::container::Demuxer;
use crate::decode::{InterruptFlag, VideoError};
use crate::format::VideoAudioCodec;
use crate::source::VideoSource;

/// Opus always decodes at this rate, regardless of its recorded input rate.
pub(crate) const OUTPUT_SAMPLE_RATE: u32 = 48_000;

/// The longest frame Opus can carry, 120 ms at 48 kHz, per channel.
pub(crate) const MAX_FRAME_SAMPLES: usize = 5_760;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PumpStatus {
    Full,
    Finished,
}

/// One soundtrack decoder, owned and driven only by its playback worker.
pub(crate) struct OpusStreamDecoder {
    demuxer: Demuxer,
    decoder: ropus::Decoder,
    frame: Vec<f32>,
    channels: u16,
    pre_skip: usize,
    initial_pre_skip: usize,
    target_frames: Option<u64>,
    position_frames: u64,
    pending_start: usize,
    pending_frames: usize,
    seek_target: Option<f64>,
    packets_finished: bool,
}

impl OpusStreamDecoder {
    pub(crate) fn open(
        source: Arc<dyn VideoSource>,
        video_duration: f64,
        interrupt: Arc<InterruptFlag>,
    ) -> Result<Option<Self>, VideoError> {
        let demuxer = Demuxer::open(source, interrupt)?;
        let Some(track) = demuxer.audio() else {
            return Ok(None);
        };
        if track.metadata.codec != VideoAudioCodec::Opus {
            return Err(VideoError::Unsupported(format!(
                "the Rust audio path decodes Opus, not {}",
                track.metadata.codec
            )));
        }
        let channel_count = usize::from(track.metadata.channels);
        let audio_channels = track.metadata.channels;
        let channels = opus_channels(audio_channels)?;
        let initial_pre_skip = pre_skip(track.extra_data.as_deref());
        let target_frames = duration_frames(video_duration)?;
        let decoder = ropus::Decoder::new(OUTPUT_SAMPLE_RATE, channels)
            .map_err(|error| VideoError::Decode(format!("open Opus decoder: {error:?}")))?;
        let sample_count = MAX_FRAME_SAMPLES
            .checked_mul(channel_count)
            .ok_or_else(|| VideoError::Decode("Opus packet buffer size overflow".into()))?;
        let mut frame = Vec::new();
        frame
            .try_reserve_exact(sample_count)
            .map_err(|_| VideoError::Decode("Opus packet buffer allocation is too large".into()))?;
        frame.resize(sample_count, 0.0);

        Ok(Some(Self {
            demuxer,
            decoder,
            frame,
            channels: audio_channels,
            pre_skip: initial_pre_skip,
            initial_pre_skip,
            target_frames,
            position_frames: 0,
            pending_start: 0,
            pending_frames: 0,
            seek_target: None,
            packets_finished: false,
        }))
    }

    pub(crate) fn channels(&self) -> u16 {
        self.channels
    }

    #[cfg(test)]
    pub(crate) fn packet_buffer_bytes(&self) -> usize {
        self.frame
            .capacity()
            .saturating_mul(std::mem::size_of::<f32>())
    }

    /// Discard decoder state and position the next produced sample at `time`.
    pub(crate) fn seek(&mut self, time: f64) -> Result<(), VideoError> {
        if !time.is_finite() {
            return Err(VideoError::Decode("audio seek time must be finite".into()));
        }
        let requested = seconds_to_frames(time.max(0.0))?;
        let position = self
            .target_frames
            .map_or(requested, |target| requested.min(target));
        let position_seconds = position as f64 / f64::from(OUTPUT_SAMPLE_RATE);
        let positioned_on_packet = self.demuxer.seek_audio(position_seconds)?;
        self.decoder = ropus::Decoder::new(OUTPUT_SAMPLE_RATE, opus_channels(self.channels)?)
            .map_err(|error| VideoError::Decode(format!("reset Opus decoder: {error:?}")))?;
        self.position_frames = position;
        self.pending_start = 0;
        self.pending_frames = 0;
        self.packets_finished = !positioned_on_packet;
        if position == 0 {
            self.pre_skip = self.initial_pre_skip;
            self.seek_target = None;
        } else if positioned_on_packet {
            self.pre_skip = 0;
            self.seek_target = Some(position_seconds);
        } else {
            self.pre_skip = 0;
            self.seek_target = None;
        }
        Ok(())
    }

    /// Fill every frame the ring currently accepts, retaining at most one
    /// decoded packet suffix for the next call.
    pub(crate) fn pump(
        &mut self,
        producer: &mut StreamingVoiceProducer,
        looping: bool,
    ) -> Result<PumpStatus, VideoError> {
        loop {
            if self.pending_frames > 0 {
                let channels = usize::from(self.channels);
                let start = self.pending_start * channels;
                let end = start + self.pending_frames * channels;
                let written = producer.write_interleaved(&self.frame[start..end]);
                self.pending_start += written;
                self.pending_frames -= written;
                self.position_frames = self.position_frames.saturating_add(written as u64);
                if self.pending_frames > 0 || written == 0 {
                    return Ok(PumpStatus::Full);
                }
                continue;
            }

            if self.at_timeline_end() {
                if looping {
                    self.seek(0.0)?;
                    continue;
                }
                producer.finish();
                return Ok(PumpStatus::Finished);
            }

            if producer.writable_frames() == 0 {
                return Ok(PumpStatus::Full);
            }

            if self.packets_finished {
                self.prepare_silence();
                continue;
            }

            let Some(packet) = self.demuxer.next_audio_packet()? else {
                self.packets_finished = true;
                continue;
            };
            let decoded_frames = self
                .decoder
                .decode_float(&packet.data, &mut self.frame, ropus::DecodeMode::Normal)
                .map_err(|error| VideoError::Decode(format!("decode Opus packet: {error:?}")))?;
            if decoded_frames > MAX_FRAME_SAMPLES {
                return Err(VideoError::Decode(format!(
                    "Opus packet decoded {decoded_frames} frames, over the {MAX_FRAME_SAMPLES} frame limit"
                )));
            }
            self.prepare_packet(decoded_frames, packet.pts)?;
        }
    }

    fn prepare_packet(
        &mut self,
        decoded_frames: usize,
        packet_pts: Option<f64>,
    ) -> Result<(), VideoError> {
        let mut skip = self.pre_skip.min(decoded_frames);
        self.pre_skip -= skip;

        if self.pre_skip == 0 {
            if let Some(target) = self.seek_target {
                let target_skip = packet_pts
                    .map(|pts| seconds_to_frames((target - pts).max(0.0)))
                    .transpose()?
                    .unwrap_or(0);
                skip = skip.max(usize::try_from(target_skip).unwrap_or(usize::MAX));
                if skip < decoded_frames {
                    self.seek_target = None;
                }
            }
        }

        if skip >= decoded_frames {
            return Ok(());
        }
        let available = decoded_frames - skip;
        let remaining = self
            .target_frames
            .map(|target| target.saturating_sub(self.position_frames))
            .unwrap_or(u64::MAX);
        self.pending_start = skip;
        self.pending_frames = available.min(usize::try_from(remaining).unwrap_or(usize::MAX));
        Ok(())
    }

    fn prepare_silence(&mut self) {
        let remaining = self
            .target_frames
            .map(|target| target.saturating_sub(self.position_frames))
            .unwrap_or(0);
        self.pending_start = 0;
        self.pending_frames =
            MAX_FRAME_SAMPLES.min(usize::try_from(remaining).unwrap_or(usize::MAX));
        let samples = self.pending_frames * usize::from(self.channels);
        self.frame[..samples].fill(0.0);
    }

    fn at_timeline_end(&self) -> bool {
        if self.pending_frames > 0 {
            return false;
        }
        match self.target_frames {
            Some(target) => self.position_frames >= target,
            None => self.packets_finished,
        }
    }
}

/// Fixed decoded PCM owned across the mixer voice and decoder packet scratch.
#[cfg(test)]
pub(crate) fn pcm_working_set_bytes(channels: u16) -> usize {
    debug_assert_eq!(STREAMING_VOICE_LATENCY_MS, 120);
    MAX_FRAME_SAMPLES
        .saturating_mul(usize::from(channels))
        .saturating_mul(std::mem::size_of::<f32>())
        .saturating_mul(3)
}

fn opus_channels(channels: u16) -> Result<ropus::Channels, VideoError> {
    match channels {
        1 => Ok(ropus::Channels::Mono),
        2 => Ok(ropus::Channels::Stereo),
        other => Err(VideoError::Unsupported(format!(
            "Opus with {other} channels needs the multistream decoder"
        ))),
    }
}

fn duration_frames(duration: f64) -> Result<Option<u64>, VideoError> {
    if !duration.is_finite() || duration <= 0.0 {
        return Ok(None);
    }
    seconds_to_frames(duration).map(Some)
}

fn seconds_to_frames(seconds: f64) -> Result<u64, VideoError> {
    let frames = seconds * f64::from(OUTPUT_SAMPLE_RATE);
    if !frames.is_finite() || frames < 0.0 || frames > u64::MAX as f64 {
        return Err(VideoError::Decode(
            "video duration is too large for streaming audio".into(),
        ));
    }
    Ok(frames.round() as u64)
}

/// The encoder's priming sample count from the `OpusHead` setup bytes.
fn pre_skip(extra_data: Option<&[u8]>) -> usize {
    extra_data
        .filter(|data| data.len() >= 12 && data.starts_with(b"OpusHead"))
        .map(|data| usize::from(u16::from_le_bytes([data[10], data[11]])))
        .unwrap_or(0)
}
