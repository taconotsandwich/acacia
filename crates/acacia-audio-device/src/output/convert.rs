use super::prepared::PreparedConsumer;
use acacia_audio_core::ChannelMixMatrixInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::resample::{
    ResampleHistory, ResampleScratch, ResampleSpec, convert_source_format_into, snap_source_frame,
    streaming_input_frames,
};
use acacia_audio_mixer::pcm::AudioPcmFormat;

const CHUNK_FRAMES: usize = 256;
test_access! {

/// Fractional playback position and past PCM belong to the mixer, not a device.
pub(super) struct OutputCursor {
    phase: f64,
    history: Vec<ResampleHistory>,
    generation: u64,
    _reservation: acacia_audio_core::memory::MemoryReservation,
}
}

impl OutputCursor {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn phase(&self, generation: u64) -> f64 {
        if self.generation == generation {
            self.phase
        } else {
            0.0
        }
    }
    test_access! {

        pub(super) fn new(
            channels: u16,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Self, acacia_audio_core::AudioError> {
            if !(1..=64).contains(&channels) {
                return Err(acacia_audio_core::AudioError::InvalidParameter {
                    name: "output history",
                    reason: "requires 1..=64 channels",
                });
            }
            let bytes = usize::from(channels).div_ceil(8) * size_of::<ResampleHistory>();
            let reservation = memory.reserve(
                acacia_audio_core::AudioMemoryCategory::Streams,
                bytes as u64,
            )?;
            Ok(Self {
                phase: 0.0,
                history: (0..usize::from(channels).div_ceil(8))
                    .map(|_| ResampleHistory::default())
                    .collect(),
                generation: 0,
                _reservation: reservation,
            })
        }
    }

    fn advance(&mut self, input: &[f32], frames: usize, channels: usize) {
        for (bank, history) in self.history.iter_mut().enumerate() {
            history.advance_channels(
                input,
                frames,
                channels,
                bank * 8..(bank * 8 + 8).min(channels),
            );
        }
    }

    pub(super) fn advance_manual(
        &mut self,
        input: &[f32],
        frames: usize,
        channels: usize,
        generation: u64,
    ) {
        if self.generation != generation {
            self.phase = 0.0;
            for history in &mut self.history {
                history.clear();
            }
            self.generation = generation;
        }
        self.advance(input, frames, channels);
    }
}
test_access! {

/// All conversion storage and filter coefficients are prepared before a stream
/// starts. A retired device keeps its own scratch until its owner drops it.
pub(super) struct FormatAdapter {
    source: AudioPcmFormat,
    mix_matrix: Option<acacia_audio_core::ChannelMixMatrix>,
    pub(super) destination: AudioPcmFormat,
    source_pcm: Vec<f32>,
    bank_pcm: Vec<f32>,
    converted: Vec<f32>,
    mixed: Vec<f32>,
    scratch: ResampleScratch,
    _reservation: acacia_audio_core::memory::MemoryReservation,
}
}

impl FormatAdapter {
    test_access! {
        pub(super) fn new(
            source: AudioPcmFormat,
            destination: AudioPcmFormat,
            layout: &acacia_audio_core::SpeakerLayout,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Self, acacia_audio_core::AudioError> {
            Self::prepare(source, destination, layout, None, memory)
        }
    }

    test_access! {

        #[cfg(any(
            target_os = "macos",
            target_os = "ios",
            any(test, feature = "test-support")
        ))]
        pub(super) fn with_layout(
            source: AudioPcmFormat,
            destination: AudioPcmFormat,
            layout: &acacia_audio_core::SpeakerLayout,
            destination_layout: &acacia_audio_core::SpeakerLayout,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Self, acacia_audio_core::AudioError> {
            Self::prepare(
                source,
                destination,
                layout,
                Some(destination_layout),
                memory,
            )
        }
    }

    test_access! {

        fn prepare(
            source: AudioPcmFormat,
            destination: AudioPcmFormat,
            layout: &acacia_audio_core::SpeakerLayout,
            destination_layout: Option<&acacia_audio_core::SpeakerLayout>,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Self, acacia_audio_core::AudioError> {
            let invalid = |reason| acacia_audio_core::AudioError::InvalidParameter {
                name: "output conversion",
                reason,
            };
            if source.sample_rate == 0
                || destination.sample_rate == 0
                || layout.channels() != usize::from(source.channels)
                || destination_layout
                    .is_some_and(|layout| layout.channels() != usize::from(destination.channels))
                || !(1..=64).contains(&source.channels)
                || !(1..=64).contains(&destination.channels)
            {
                return Err(invalid(
                    "requires a nonzero rate and matching 1..=64 channel layouts",
                ));
            }
            let frames = streaming_input_frames(
                CHUNK_FRAMES,
                1.0,
                source.sample_rate as f64,
                destination.sample_rate,
            );
            if frames > 65_536 {
                return Err(invalid("sample-rate ratio exceeds conversion capacity"));
            }
            let channels = usize::from(source.channels);
            let matrix_bytes = channels * usize::from(destination.channels) * size_of::<f32>();
            let layout_bytes = if destination_layout.is_none() && destination.channels <= 2 {
                usize::from(destination.channels) * size_of::<acacia_audio_core::Speaker>()
            } else {
                0
            };
            let pcm_bytes =
                (frames * (channels + 8) + CHUNK_FRAMES * (channels + 8)) * size_of::<f32>();
            let mut reservation = memory.reserve(
                acacia_audio_core::AudioMemoryCategory::Streams,
                (pcm_bytes + ResampleScratch::storage_bytes() + matrix_bytes + layout_bytes) as u64,
            )?;
            let mut scratch = ResampleScratch::new(memory)?;
            let generated_layout = if destination_layout.is_none() {
                Some(acacia_audio_core::SpeakerLayout::for_channels(
                    destination.channels,
                )?)
            } else {
                None
            };
            let destination_layout = destination_layout
                .or(generated_layout.as_ref())
                .expect("destination layout is prepared");
            let matrix = acacia_audio_core::ChannelMixMatrix::for_layouts(layout, destination_layout);
            let identity = source.channels == destination.channels
                && matrix.gains().iter().enumerate().all(|(index, gain)| {
                    *gain
                        == if index / channels == index % channels {
                            1.0
                        } else {
                            0.0
                        }
                });
            let mix_matrix = if identity {
                drop(matrix);
                drop(reservation.split(matrix_bytes as u64));
                None
            } else {
                Some(matrix)
            };
            drop(generated_layout);
            drop(reservation.split(layout_bytes as u64));
            scratch.prepare_rate(source.sample_rate as f64 / destination.sample_rate as f64);
            Ok(Self {
                source,
                mix_matrix,
                destination,
                source_pcm: vec![0.0; frames * channels],
                bank_pcm: Vec::with_capacity(frames * 8),
                converted: Vec::with_capacity(CHUNK_FRAMES * 8),
                mixed: vec![0.0; CHUNK_FRAMES * channels],
                scratch,
                _reservation: reservation,
            })
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn source_frames(&self, device_frames: usize) -> usize {
        // Include the maximum fractional phase retained from the previous port.
        streaming_input_frames(
            device_frames,
            1.0,
            self.source.sample_rate as f64,
            self.destination.sample_rate,
        )
    }

    pub(super) fn request_frames(&self, consumer: &PreparedConsumer, phase: f64, frames: usize) {
        consumer.request_frames(
            streaming_input_frames(
                frames,
                phase,
                self.source.sample_rate as f64,
                self.destination.sample_rate,
            ),
            (frames as f64 * self.source.sample_rate as f64 / self.destination.sample_rate as f64)
                .ceil() as usize,
        );
    }
    test_access! {

        pub(super) fn render(
            &mut self,
            consumer: &mut PreparedConsumer,
            cursor: &mut OutputCursor,
            output: &mut [f32],
        ) -> usize {
            output.fill(0.0);
            if consumer.is_paused() {
                return 0;
            }
            let generation = consumer.generation();
            if cursor.generation != generation {
                cursor.phase = 0.0;
                for history in &mut cursor.history {
                    history.clear();
                }
                cursor.generation = generation;
            }
            let channels = usize::from(self.source.channels);
            let device_channels = usize::from(self.destination.channels);
            if self.source == self.destination && self.mix_matrix.is_none() && cursor.phase == 0.0 {
                let missing = consumer.render(output);
                cursor.advance(output, output.len() / channels, channels);
                return missing;
            }
            let ratio = self.source.sample_rate as f64 / self.destination.sample_rate as f64;
            let frames = output.len() / device_channels;
            self.request_frames(consumer, cursor.phase, frames);
            let mut missing = 0;
            for chunk in output.chunks_mut(CHUNK_FRAMES * device_channels) {
                let frames = chunk.len() / device_channels;
                let needed = streaming_input_frames(
                    frames,
                    cursor.phase,
                    self.source.sample_rate as f64,
                    self.destination.sample_rate,
                );
                let input = &mut self.source_pcm[..needed * channels];
                let absent = consumer.peek(input);
                let next = snap_source_frame(cursor.phase + frames as f64 * ratio);
                let consumed = next.floor() as usize;
                for (bank, history) in cursor.history.iter().enumerate() {
                    let first = bank * 8;
                    let count = (channels - first).min(8);
                    self.bank_pcm.clear();
                    for frame in input.chunks_exact(channels) {
                        self.bank_pcm
                            .extend_from_slice(&frame[first..first + count]);
                    }
                    convert_source_format_into(
                        &self.bank_pcm,
                        ResampleSpec {
                            mix_matrix: None,
                            render_samples: true,
                            history: history.samples(),
                            input_channels: count,
                            source_rate: (self.source.sample_rate as f64).into(),
                            output_rate: self.destination.sample_rate,
                            source_phase: cursor.phase,
                            output_channels: count,
                            max_output_frames: frames,
                        },
                        &mut self.converted,
                        &mut self.scratch,
                    );
                    for (frame, samples) in self.converted.chunks_exact(count).enumerate() {
                        self.mixed[frame * channels + first..frame * channels + first + count]
                            .copy_from_slice(samples);
                    }
                }
                for (source, destination) in self.mixed[..frames * channels]
                    .chunks_exact(channels)
                    .zip(chunk.chunks_exact_mut(device_channels))
                {
                    if let Some(matrix) = &self.mix_matrix {
                        matrix.process_frame(source, destination);
                    } else {
                        destination.copy_from_slice(source);
                    }
                }
                cursor.advance(input, consumed, channels);
                cursor.phase = next - consumed as f64;
                let absent = absent.max(consumer.commit(consumed));
                missing += ((absent as f64 / ratio).ceil() as usize).min(frames);
            }
            missing
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../tests/output/convert.rs"]
#[cfg(feature = "test-support")]
pub mod tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../tests/output/convert.rs"]
#[cfg(not(feature = "test-support"))]
mod tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../tests/output/conversion_memory.rs"]
#[cfg(feature = "test-support")]
pub mod memory_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../tests/output/conversion_memory.rs"]
#[cfg(not(feature = "test-support"))]
mod memory_tests;
