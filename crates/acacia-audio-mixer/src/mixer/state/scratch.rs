use super::{RenderLimits, reverb_zones};

use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory, memory::MemoryReservation};
test_access! {

pub(super) struct RenderScratch {
    pub(super) speaker_output: Option<acacia_audio_spatial::spatial::speaker_output::SpeakerOutput>,
    pub(super) sidechain_inputs: acacia_audio_voice::voice::sidechain::SidechainInputs,
    pub(super) effect_modulation: acacia_audio_voice::voice::modulation::block::ModulationBlock,
    pub(super) resample: acacia_audio_core::resample::ResampleScratch,
#[cfg(feature="test-support")]
    pub decoded: Vec<f32>,
#[cfg(not(feature="test-support"))]
    pub(super) decoded: Vec<f32>,
#[cfg(feature="test-support")]
    pub channel_matched: Vec<f32>,
#[cfg(not(feature="test-support"))]
    pub(super) channel_matched: Vec<f32>,
    pub(super) soundfield_decoded: Vec<f32>,
#[cfg(feature="test-support")]
    pub processed: Vec<f32>,
#[cfg(not(feature="test-support"))]
    pub(super) processed: Vec<f32>,
    pub(super) pre_fader: Vec<f32>,
    pub(super) playback_rate_source: Vec<f32>,
    pub(super) playback_rates: Vec<f64>,
    pub(super) tape_gains: Vec<f32>,
    pub(super) transpositions: Vec<f32>,
    pub(super) send_gains: Vec<[f32; reverb_zones::MAX_ROUTE_SENDS]>,
    pub(super) send_modulated: [bool; reverb_zones::MAX_ROUTE_SENDS],
    pub(super) send_buffer: Vec<f32>,
    shape: Shape,
    memory: AudioMemory,
    _reservation: MemoryReservation,
}
}

impl std::fmt::Debug for RenderScratch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenderScratch")
            .field("shape", &self.shape)
            .field("storage", &self._reservation)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug)]
struct Shape {
    frames: usize,
    decoded: usize,
    samples: usize,
    source: usize,
}

impl Shape {
    test_access! {
        fn new(limits: RenderLimits) -> Result<Self, AudioError> {
            let limits = limits.normalized();
            Ok(Self {
                frames: limits.max_frames,
                decoded: limits.decoded_capacity(),
                samples: limits
                    .max_frames
                    .checked_mul(limits.out_channels)
                    .ok_or_else(overflow)?,
                source: limits
                    .max_frames
                    .checked_mul(limits.out_channels.max(4))
                    .ok_or_else(overflow)?,
            })
        }
    }

    fn fits(self, required: Self) -> bool {
        self.frames >= required.frames
            && self.decoded >= required.decoded
            && self.samples >= required.samples
            && self.source >= required.source
    }

    fn bytes(self) -> Result<u64, AudioError> {
        let allocations = [
            bytes::<f32>(self.decoded)?,
            bytes::<f32>(self.samples)?
                .checked_mul(3)
                .ok_or_else(overflow)?,
            bytes::<f32>(self.source)?
                .checked_mul(3)
                .ok_or_else(overflow)?,
            bytes::<f64>(self.frames)?,
            bytes::<f32>(self.frames)?
                .checked_mul(2)
                .ok_or_else(overflow)?,
            bytes::<[f32; reverb_zones::MAX_ROUTE_SENDS]>(self.frames)?,
            bytes::<[f32; acacia_audio_voice::voice::modulation::MAX_MODULATORS]>(self.frames)?
                .checked_mul(2)
                .ok_or_else(overflow)?,
            acacia_audio_core::resample::ResampleScratch::storage_bytes() as u64,
        ];
        allocations.into_iter().try_fold(0_u64, |total, value| {
            total.checked_add(value).ok_or_else(overflow)
        })
    }
}

fn overflow() -> AudioError {
    AudioError::InvalidParameter {
        name: "mixer scratch",
        reason: "render capacity exceeds the addressable range",
    }
}

fn bytes<T>(count: usize) -> Result<u64, AudioError> {
    count
        .checked_mul(size_of::<T>())
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .map(|bytes| bytes as u64)
        .ok_or_else(overflow)
}

impl RenderScratch {
    test_access! {
        pub(super) fn memory(&self) -> &AudioMemory {
            &self.memory
        }
    }
    test_access! {


        pub(super) fn new(limits: RenderLimits, memory: &AudioMemory) -> Result<Self, AudioError> {
            let shape = Shape::new(limits)?;
            let reservation = memory.reserve(AudioMemoryCategory::Dsp, shape.bytes()?)?;
            let resample = acacia_audio_core::resample::ResampleScratch::new(memory)?;
            let mut sidechain_inputs = acacia_audio_voice::voice::sidechain::SidechainInputs::default();
            sidechain_inputs.reserve(shape.frames);
            let mut effect_modulation = acacia_audio_voice::voice::modulation::block::ModulationBlock::default();
            effect_modulation.reserve(shape.frames);
            Ok(Self {
                speaker_output: None,
                sidechain_inputs,
                effect_modulation,
                resample,
                decoded: Vec::with_capacity(shape.decoded),
                channel_matched: Vec::with_capacity(shape.source),
                soundfield_decoded: Vec::with_capacity(shape.source),
                processed: Vec::with_capacity(shape.samples),
                pre_fader: Vec::with_capacity(shape.samples),
                playback_rate_source: Vec::with_capacity(shape.source),
                playback_rates: Vec::with_capacity(shape.frames),
                tape_gains: Vec::with_capacity(shape.frames),
                transpositions: Vec::with_capacity(shape.frames),
                send_gains: Vec::with_capacity(shape.frames),
                send_modulated: [false; reverb_zones::MAX_ROUTE_SENDS],
                send_buffer: Vec::with_capacity(shape.samples),
                shape,
                memory: memory.clone(),
                _reservation: reservation,
            })
        }
    }

    test_access! {

        pub(super) fn prepare(&mut self, limits: RenderLimits) -> Result<(), AudioError> {
            let required = Shape::new(limits)?;
            // Validate every allocation before changing any prepared storage.
            required.bytes()?;
            if !self.shape.fits(required) {
                // The old buffers remain usable until the full overlap is admitted.
                let mut next = Self::new(limits, &self.memory)?;
                next.speaker_output = self.speaker_output.take();
                *self = next;
            }
            self.playback_rates.clear();
            self.playback_rate_source.clear();
            self.clear();
            Ok(())
        }
    }

    pub(super) fn clear(&mut self) {
        self.decoded.clear();
        self.channel_matched.clear();
        self.soundfield_decoded.clear();
        self.processed.clear();
        self.pre_fader.clear();
        self.send_gains.clear();
        self.send_modulated.fill(false);
        self.send_buffer.clear();
    }
}
