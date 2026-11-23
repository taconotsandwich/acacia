use acacia_audio_core::PreparedResampleHistoryInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::resample::{
    self, PreparedResampleHistory, ResampleHistory, ResampleScratch, ResampleSpec,
};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_mixer::input::timestamp::AudioTimestampSource;
use acacia_audio_mixer::input::timestamp::CaptureTimestamp;
use acacia_audio_mixer::pcm::AudioPcmFormat;

const CHUNK: usize = 256;
test_access! {

/// Conversion storage belongs to one device. The capture ring keeps its format
/// and frame coordinates when a replacement device has a different format.
pub(crate) struct CaptureAdapter {
    device_channels: u16,
    source_channel: Option<u16>,
    source: AudioPcmFormat,
    destination: AudioPcmFormat,
    staged: Vec<f32>,
    capacity_frames: usize,
    output: Vec<f32>,
    history: ResampleHistory,
    scratch: Option<ResampleScratch>,
    phase: f64,
    origin: Option<(u64, u64)>,
    consumed: u64,
    timestamp_source: AudioTimestampSource,
    output_time: OutputTime,
    _reservation: Option<MemoryReservation>,
}
}

#[derive(Default)]
struct OutputTime {
    // Nanoseconds multiplied by the output rate, preserving sub-nanosecond
    // remainders across arbitrarily small delivered blocks.
    next: u128,
}

impl OutputTime {
    fn stamp(&mut self, mut time: CaptureTimestamp, frames: usize, rate: u32) -> CaptureTimestamp {
        // Some hosts clamp a latency correction to the preceding callback's
        // first-frame time. Our delivered frames have already advanced beyond
        // it. Preserve that progress and identify the extrapolation as estimated
        // until the host catches up; never relabel it as a fresh host timestamp.
        let floor = (self.next / u128::from(rate)).min(u128::from(u64::MAX)) as u64;
        if time.host_time_nanos < floor {
            let callback = time
                .host_time_nanos
                .saturating_add(time.callback_delay_nanos);
            time.host_time_nanos = floor;
            time.callback_delay_nanos = callback.saturating_sub(floor);
            time.source = AudioTimestampSource::Estimated;
        }
        self.next = self
            .next
            .max(u128::from(time.host_time_nanos) * u128::from(rate))
            .saturating_add(frames as u128 * 1_000_000_000);
        time
    }
}

impl CaptureAdapter {
    test_access! {
        pub(crate) fn new(
            source: AudioPcmFormat,
            destination: AudioPcmFormat,
            source_channel: Option<u16>,
            memory: Option<&AudioMemory>,
        ) -> Result<Self, AudioError> {
            if source.sample_rate == 0
                || destination.sample_rate == 0
                || !(1..=super::super::MAX_CHANNELS).contains(&source.channels)
                || !(1..=super::super::MAX_CHANNELS).contains(&destination.channels)
            {
                return Err(AudioError::InvalidParameter {
                    name: "capture conversion",
                    reason: "requires a nonzero rate and 1..=64 channels",
                });
            }
            let device_channels = source.channels;
            if source_channel.is_some_and(|channel| channel >= device_channels) {
                return Err(AudioError::InvalidParameter {
                    name: "source_channel",
                    reason: "selected channel is unavailable on the input device",
                });
            }
            let source = AudioPcmFormat {
                channels: if source_channel.is_some() {
                    1
                } else {
                    device_channels
                },
                ..source
            };
            let capacity_frames = resample::streaming_input_frames(
                CHUNK,
                1.0,
                source.sample_rate as f64,
                destination.sample_rate,
            )
            .saturating_add(CHUNK);
            if capacity_frames > 65_536 {
                return Err(AudioError::InvalidParameter {
                    name: "capture conversion",
                    reason: "sample-rate ratio exceeds conversion capacity",
                });
            }
            let converting = source != destination;
            let capacity_frames = if converting { capacity_frames } else { 0 };
            let output_samples = if converting {
                CHUNK * usize::from(destination.channels)
            } else {
                0
            };
            let bytes = if converting {
                (capacity_frames * usize::from(source.channels) + output_samples) * size_of::<f32>()
                    + ResampleScratch::storage_bytes()
                    + PreparedResampleHistory::storage_bytes(source.channels)
            } else {
                0
            };
            let mut reservation = memory
                .filter(|_| converting)
                .map(|memory| memory.reserve(AudioMemoryCategory::Streams, bytes as u64))
                .transpose()?;
            let scratch = converting
                .then(|| {
                    let mut scratch = ResampleScratch::new(&memory.cloned().unwrap_or_default())?;
                    scratch.prepare_rate(
                        f64::from(source.sample_rate) / f64::from(destination.sample_rate),
                    );
                    Ok::<_, AudioError>(scratch)
                })
                .transpose()?;
            let history = if converting {
                PreparedResampleHistory::from_admitted(
                    source.channels,
                    reservation.as_mut().map(|storage| {
                        storage.split(PreparedResampleHistory::storage_bytes(source.channels) as u64)
                    }),
                )?
            } else {
                PreparedResampleHistory::default()
            };
            Ok(Self {
                device_channels,
                source_channel,
                source,
                destination,
                capacity_frames,
                staged: Vec::with_capacity(capacity_frames * usize::from(source.channels)),
                output: Vec::with_capacity(output_samples),
                history: ResampleHistory::new(history),
                scratch,
                phase: 0.0,
                origin: None,
                consumed: 0,
                timestamp_source: AudioTimestampSource::Estimated,
                output_time: OutputTime::default(),
                _reservation: reservation,
            })
        }
    }

    pub(crate) fn reset(&mut self) {
        self.staged.clear();
        self.history.clear();
        self.phase = 0.0;
        self.origin = None;
        self.consumed = 0;
        self.output_time = OutputTime::default();
    }
    test_access! {

        pub(crate) fn push(
            &mut self,
            input: &[f32],
            time: CaptureTimestamp,
            mut write: impl FnMut(&[f32], CaptureTimestamp),
        ) {
            if let Some(channel) = self.source_channel {
                let channels = usize::from(self.device_channels);
                let input = &input[..input.len() / channels * channels];
                let mut mono = [0.0; CHUNK];
                for (index, block) in input.chunks(CHUNK * channels).enumerate() {
                    let frames = block.len() / channels;
                    for (sample, frame) in mono.iter_mut().zip(block.chunks_exact(channels)) {
                        *sample = frame[usize::from(channel)];
                    }
                    self.push_converted(
                        &mono[..frames],
                        time.advance(index * CHUNK, self.source.sample_rate),
                        &mut write,
                    );
                }
            } else {
                self.push_converted(input, time, &mut write);
            }
        }
    }

    fn push_converted(
        &mut self,
        input: &[f32],
        time: CaptureTimestamp,
        write: &mut impl FnMut(&[f32], CaptureTimestamp),
    ) {
        let channels = usize::from(self.source.channels);
        let mut input = &input[..input.len() / channels * channels];
        if input.is_empty() {
            return;
        }
        if self.source == self.destination {
            let time = self.output_time.stamp(
                time,
                input.len() / usize::from(self.destination.channels),
                self.destination.sample_rate,
            );
            write(input, time);
            return;
        }
        self.origin = Some((
            time.host_time_nanos,
            self.consumed
                .saturating_add((self.staged.len() / channels) as u64),
        ));
        self.timestamp_source = time.source;
        let callback_time = time
            .host_time_nanos
            .saturating_add(time.callback_delay_nanos);
        while !input.is_empty() {
            let room = self.capacity_frames * channels - self.staged.len();
            let take = room.min(input.len());
            self.staged.extend_from_slice(&input[..take]);
            input = &input[take..];
            while self.convert(callback_time, write) {}
            debug_assert!(self.staged.len() < self.capacity_frames * channels);
        }
    }
    test_access! {

        fn convert(
            &mut self,
            callback_time: u64,
            write: &mut impl FnMut(&[f32], CaptureTimestamp),
        ) -> bool {
            let channels = usize::from(self.source.channels);
            let source_rate = f64::from(self.source.sample_rate);
            let frames = self.staged.len() / channels;
            let usable = frames.saturating_sub(resample::filter_lookahead(
                source_rate,
                self.destination.sample_rate,
                self.phase,
            ));
            let mut count = resample::available_output_frames(
                usable,
                self.phase,
                source_rate,
                self.destination.sample_rate,
            )
            .min(CHUNK);
            while count > 0
                && resample::streaming_input_frames(
                    count,
                    self.phase,
                    source_rate,
                    self.destination.sample_rate,
                ) > frames
            {
                count -= 1;
            }
            if count == 0 {
                return false;
            }
            let (anchor, anchor_frame) = self.origin.unwrap();
            let offset = (i128::from(self.consumed) - i128::from(anchor_frame)) * 1_000_000_000
                / i128::from(self.source.sample_rate);
            let fractional = (self.phase * 1_000_000_000.0 / source_rate).round() as i128;
            let host_time_nanos =
                (i128::from(anchor) + offset + fractional).clamp(0, i128::from(u64::MAX)) as u64;
            let next = resample::convert_source_format_into(
                &self.staged,
                ResampleSpec {
                    mix_matrix: None,
                    render_samples: true,
                    history: self.history.samples(),
                    input_channels: channels,
                    source_rate: source_rate.into(),
                    output_rate: self.destination.sample_rate,
                    source_phase: self.phase,
                    output_channels: usize::from(self.destination.channels),
                    max_output_frames: count,
                },
                &mut self.output,
                self.scratch
                    .as_mut()
                    .expect("conversion scratch was prepared"),
            );
            let time = self.output_time.stamp(
                CaptureTimestamp {
                    host_time_nanos,
                    callback_delay_nanos: callback_time.saturating_sub(host_time_nanos),
                    source: self.timestamp_source,
                },
                self.output.len() / usize::from(self.destination.channels),
                self.destination.sample_rate,
            );
            write(&self.output, time);
            let consumed = next.floor() as usize;
            self.history.advance(&self.staged, consumed, channels);
            self.staged.copy_within(consumed * channels.., 0);
            self.staged
                .truncate(self.staged.len() - consumed * channels);
            self.consumed = self.consumed.saturating_add(consumed as u64);
            self.phase = next - consumed as f64;
            true
        }
    }
}

#[cfg(test)]
#[path = "../../tests/input/native_conversion.rs"]
pub(crate) mod tests;
