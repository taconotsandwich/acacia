use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use acacia_audio_core::{
    AudioError, AudioMemory, AudioMemoryCategory, ChannelMixMatrix, SpeakerLayout,
};
use acacia_audio_mixer::config::db_to_linear;
use acacia_audio_mixer::pcm::AudioPcmFormat;
use acacia_audio_mixer::pcm::AudioPcmStatus;
use acacia_audio_mixer::pcm::AudioPcmSubscription;

/// Queued before a device stream starts taking frames, so the first callback
/// does not catch the bus empty.
const PREROLL_FRAMES: usize = 1024;
const SCRATCH_FRAMES: usize = 256;
/// Volume moves over this much of a second.
const RAMP_DIVISOR: u32 = 200;
test_access! {

/// What a stream thread and the main thread both see. Only the lost path
/// takes the lock, and it runs on the host's error callback, not the render.
pub(in crate::state::output) struct SecondaryShared {
    gain_bits: AtomicU32,
    lost: AtomicBool,
    error: Mutex<Option<String>>,
    available: AtomicUsize,
    dropped: AtomicU64,
    finished: AtomicBool,
    written: AtomicU64,
    underruns: AtomicU64,
}
}

impl SecondaryShared {
    test_access! {
        pub(super) fn new(volume_db: f32) -> Self {
            Self {
                gain_bits: AtomicU32::new(db_to_linear(volume_db).to_bits()),
                lost: AtomicBool::new(false),
                error: Mutex::new(None),
                available: AtomicUsize::new(0),
                dropped: AtomicU64::new(0),
                finished: AtomicBool::new(false),
                written: AtomicU64::new(0),
                underruns: AtomicU64::new(0),
            }
        }
    }

    pub(super) fn set_volume_db(&self, volume_db: f32) {
        self.gain_bits
            .store(db_to_linear(volume_db).to_bits(), Ordering::Release);
    }
    test_access! {

        fn gain(&self) -> f32 {
            f32::from_bits(self.gain_bits.load(Ordering::Acquire))
        }
    }

    pub(super) fn report_lost(&self, error: String) {
        *self
            .error
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(error);
        self.lost.store(true, Ordering::Release);
    }

    pub(super) fn lost(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }

    pub(super) fn error(&self) -> Option<String> {
        self.error
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
    test_access! {

        pub(super) fn written(&self) -> u64 {
            self.written.load(Ordering::Relaxed)
        }
    }

    test_access! {

        pub(super) fn underruns(&self) -> u64 {
            self.underruns.load(Ordering::Relaxed)
        }
    }
    test_access! {

        pub(super) fn status(&self) -> AudioPcmStatus {
            AudioPcmStatus {
                available_frames: self.available.load(Ordering::Relaxed),
                dropped_frames: self.dropped.load(Ordering::Relaxed),
                finished: self.lost() || self.finished.load(Ordering::Acquire),
            }
        }
    }
}
test_access! {

/// Takes one bus's frames off its tap, applies the output's volume, and
/// converts channels for a device. Every step works per frame, so the result
/// does not depend on how the frames are split into reads.
pub(in crate::state::output) struct SecondaryRenderer {
    subscription: AudioPcmSubscription,
    shared: Arc<SecondaryShared>,
    sample_rate: u32,
    mix_channels: usize,
    device_channels: usize,
    matrix: Option<ChannelMixMatrix>,
    scratch: Vec<f32>,
    _scratch_reservation: Option<acacia_audio_core::memory::MemoryReservation>,
    primed: bool,
    gain: f32,
    target: f32,
    step: f32,
    remaining: u32,
    ramp_frames: u32,
}
}

impl SecondaryRenderer {
    test_access! {
        pub(super) fn new(
            subscription: AudioPcmSubscription,
            shared: Arc<SecondaryShared>,
            format: AudioPcmFormat,
        ) -> Self {
            let gain = shared.gain();
            Self {
                subscription,
                shared,
                sample_rate: format.sample_rate,
                mix_channels: usize::from(format.channels),
                device_channels: usize::from(format.channels),
                matrix: None,
                scratch: Vec::new(),
                _scratch_reservation: None,
                primed: false,
                gain,
                target: gain,
                step: 0.0,
                remaining: 0,
                ramp_frames: (format.sample_rate / RAMP_DIVISOR).max(1),
            }
        }
    }

    pub(super) fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    test_access! {

        /// Convert to a device that has another channel count than the mix.
        pub(super) fn convert_to(
            &mut self,
            mix: &SpeakerLayout,
            channels: u16,
            memory: &AudioMemory,
        ) -> Result<(), AudioError> {
            self.device_channels = usize::from(channels);
            if self.device_channels == self.mix_channels {
                return Ok(());
            }
            let samples = SCRATCH_FRAMES * self.mix_channels;
            self._scratch_reservation = Some(memory.reserve(
                AudioMemoryCategory::Streams,
                (samples * size_of::<f32>()) as u64,
            )?);
            self.scratch = vec![0.0; samples];
            self.matrix = Some(ChannelMixMatrix::for_layouts(
                mix,
                &SpeakerLayout::for_channels(channels)?,
            ));
            Ok(())
        }
    }

    pub(super) fn publish(&self) {
        let status = self.subscription.status();
        self.shared
            .available
            .store(status.available_frames, Ordering::Relaxed);
        self.shared
            .dropped
            .store(status.dropped_frames, Ordering::Relaxed);
        self.shared
            .finished
            .store(status.finished, Ordering::Release);
    }

    pub(super) fn read_checked(&mut self, output: &mut [f32]) -> Result<usize, AudioError> {
        if !output.len().is_multiple_of(self.mix_channels) {
            return Err(AudioError::InvalidParameter {
                name: "output",
                reason: "must hold whole interleaved PCM frames",
            });
        }
        let frames = self.read(output);
        self.shared
            .written
            .fetch_add(frames as u64, Ordering::Relaxed);
        self.publish();
        Ok(frames)
    }
    test_access! {

        /// Fill a device buffer, with silence for anything the bus has not made.
        /// Returns the frames that were silent because of an underrun.
        pub(super) fn render(&mut self, output: &mut [f32]) -> usize {
            let frames = output.len() / self.device_channels;
            let output = &mut output[..frames * self.device_channels];
            self.publish();
            if !self.primed {
                if self.subscription.status().available_frames < PREROLL_FRAMES {
                    output.fill(0.0);
                    return 0;
                }
                self.primed = true;
            }
            let written = self.convert(output);
            output[written * self.device_channels..].fill(0.0);
            let missing = frames - written;
            self.shared
                .written
                .fetch_add(written as u64, Ordering::Relaxed);
            if missing > 0 {
                self.shared
                    .underruns
                    .fetch_add(missing as u64, Ordering::Relaxed);
                self.primed = false;
            }
            missing
        }
    }

    test_access! {

        fn convert(&mut self, output: &mut [f32]) -> usize {
            if self.matrix.is_none() {
                return self.read(output);
            }
            let mut written = 0;
            for chunk in output.chunks_mut(SCRATCH_FRAMES * self.device_channels) {
                let frames = chunk.len() / self.device_channels;
                let mut scratch = std::mem::take(&mut self.scratch);
                let read = self.read(&mut scratch[..frames * self.mix_channels]);
                if let Some(matrix) = &self.matrix {
                    matrix
                        .process(
                            &scratch[..read * self.mix_channels],
                            &mut chunk[..read * self.device_channels],
                        )
                        .expect("a matrix built for these layouts converts whole frames");
                }
                self.scratch = scratch;
                written += read;
                if read < frames {
                    break;
                }
            }
            written
        }
    }

    fn read(&mut self, output: &mut [f32]) -> usize {
        let mut samples = 0;
        while samples < output.len() {
            match self.subscription.read(&mut output[samples..]) {
                Ok(stamp) if stamp.frames > 0 => samples += stamp.frames * self.mix_channels,
                _ => break,
            }
        }
        self.apply_gain(&mut output[..samples]);
        samples / self.mix_channels
    }

    fn apply_gain(&mut self, samples: &mut [f32]) {
        let target = self.shared.gain();
        if target.to_bits() != self.target.to_bits() {
            self.target = target;
            self.remaining = self.ramp_frames;
            self.step = (target - self.gain) / self.ramp_frames as f32;
        }
        for frame in samples.chunks_exact_mut(self.mix_channels) {
            if self.remaining > 0 {
                self.remaining -= 1;
                self.gain = if self.remaining == 0 {
                    self.target
                } else {
                    self.gain + self.step
                };
            }
            for sample in frame {
                *sample *= self.gain;
            }
        }
    }
}
