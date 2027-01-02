use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes, buffer::DspBuffer};
use acacia_audio_core::{AudioClip, AudioClipData, AudioError, AudioMemory, AudioMemoryCategory};
use std::sync::Arc;

#[cfg(feature = "test-support")]
pub mod articulation;
#[cfg(not(feature = "test-support"))]
mod articulation;
#[cfg(feature = "wav")]
#[cfg(feature = "test-support")]
pub mod dls;
#[cfg(feature = "wav")]
#[cfg(not(feature = "test-support"))]
mod dls;
#[cfg(feature = "test-support")]
pub mod recording;
#[cfg(not(feature = "test-support"))]
pub(crate) mod recording;
pub use articulation::{MidiArticulation, MidiEnvelope};

#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct MidiBankOptions {
    pub max_file_bytes: u32,
    pub max_decoded_bytes: u32,
    pub max_samples: u32,
    pub max_instruments: u32,
    pub max_regions: u32,
}

impl MidiBankOptions {
    /// Replaces [`Self::max_file_bytes`].
    pub fn with_max_file_bytes(mut self, max_file_bytes: u32) -> Self {
        self.max_file_bytes = max_file_bytes;
        self
    }

    /// Replaces [`Self::max_decoded_bytes`].
    pub fn with_max_decoded_bytes(mut self, max_decoded_bytes: u32) -> Self {
        self.max_decoded_bytes = max_decoded_bytes;
        self
    }

    /// Replaces [`Self::max_samples`].
    pub fn with_max_samples(mut self, max_samples: u32) -> Self {
        self.max_samples = max_samples;
        self
    }

    /// Replaces [`Self::max_instruments`].
    pub fn with_max_instruments(mut self, max_instruments: u32) -> Self {
        self.max_instruments = max_instruments;
        self
    }

    /// Replaces [`Self::max_regions`].
    pub fn with_max_regions(mut self, max_regions: u32) -> Self {
        self.max_regions = max_regions;
        self
    }
}

impl Default for MidiBankOptions {
    fn default() -> Self {
        Self {
            max_file_bytes: 67_108_864,
            max_decoded_bytes: 268_435_456,
            max_samples: 4096,
            max_instruments: 4096,
            max_regions: 65_536,
        }
    }
}

impl MidiBankOptions {
    pub fn validate(self) -> Result<(), AudioError> {
        if !(12..=536_870_912).contains(&self.max_file_bytes)
            || !(4..=536_870_912).contains(&self.max_decoded_bytes)
            || !(1..=65_536).contains(&self.max_samples)
            || !(1..=16_384).contains(&self.max_instruments)
            || !(1..=262_144).contains(&self.max_regions)
        {
            return Err(invalid("sample-bank limits exceed their supported ranges"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MidiKeyRange {
    pub low: u8,
    pub high: u8,
}

impl Default for MidiKeyRange {
    fn default() -> Self {
        Self { low: 0, high: 127 }
    }
}

impl MidiKeyRange {
    pub fn contains(self, key: u8) -> bool {
        (self.low..=self.high).contains(&key)
    }
    fn validate(self) -> Result<(), AudioError> {
        if self.low > self.high || self.high > 127 {
            return Err(invalid("key and velocity ranges must be ordered within 0..=127"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MidiSampleLoop {
    pub start_frame: u64,
    pub length_frames: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct MidiSampleOptions {
    pub root_key: u8,
    pub fine_tune_cents: f32,
    pub gain_db: f32,
    /// Forward loop; the amplitude envelope continues to control note release.
    pub loop_region: Option<MidiSampleLoop>,
}

impl MidiSampleOptions {
    /// Replaces [`Self::root_key`].
    pub fn with_root_key(mut self, root_key: u8) -> Self {
        self.root_key = root_key;
        self
    }

    /// Replaces [`Self::fine_tune_cents`].
    pub fn with_fine_tune_cents(mut self, fine_tune_cents: f32) -> Self {
        self.fine_tune_cents = fine_tune_cents;
        self
    }

    /// Replaces [`Self::gain_db`].
    pub fn with_gain_db(mut self, gain_db: f32) -> Self {
        self.gain_db = gain_db;
        self
    }

    /// Replaces [`Self::loop_region`].
    pub fn with_loop_region(mut self, loop_region: MidiSampleLoop) -> Self {
        self.loop_region = Some(loop_region);
        self
    }
}

impl Default for MidiSampleOptions {
    fn default() -> Self {
        Self {
            root_key: 60,
            fine_tune_cents: 0.0,
            gain_db: 0.0,
            loop_region: None,
        }
    }
}

impl MidiSampleOptions {
    fn validate(self, frames: u64) -> Result<(), AudioError> {
        if self.root_key > 127
            || !finite_range(self.fine_tune_cents, -32_768.0, 32_767.0)
            || !finite_range(self.gain_db, -3276.8, 24.0)
        {
            return Err(invalid("invalid sample root, tuning or gain"));
        }
        if self.loop_region.is_some_and(|region| {
            region.length_frames == 0
                || region
                    .start_frame
                    .checked_add(region.length_frames)
                    .is_none_or(|end| end > frames)
        }) {
            return Err(invalid("sample loop must be nonempty and contained in the PCM"));
        }
        Ok(())
    }
}

#[derive(Default, Debug, Clone, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct MidiRegion {
    pub keys: MidiKeyRange,
    pub velocities: MidiKeyRange,
    pub sample: u32,
    pub sample_options: MidiSampleOptions,
    pub key_group: u16,
    pub self_non_exclusive: bool,
    /// Replaces the instrument articulation for this region when present.
    pub articulation: Option<MidiArticulation>,
}

impl MidiRegion {
    /// Replaces [`Self::keys`].
    pub fn with_keys(mut self, keys: MidiKeyRange) -> Self {
        self.keys = keys;
        self
    }

    /// Replaces [`Self::velocities`].
    pub fn with_velocities(mut self, velocities: MidiKeyRange) -> Self {
        self.velocities = velocities;
        self
    }

    /// Replaces [`Self::sample`].
    pub fn with_sample(mut self, sample: u32) -> Self {
        self.sample = sample;
        self
    }

    /// Replaces [`Self::sample_options`].
    pub fn with_sample_options(mut self, sample_options: MidiSampleOptions) -> Self {
        self.sample_options = sample_options;
        self
    }

    /// Replaces [`Self::key_group`].
    pub fn with_key_group(mut self, key_group: u16) -> Self {
        self.key_group = key_group;
        self
    }

    /// Replaces [`Self::self_non_exclusive`].
    pub fn with_self_non_exclusive(mut self, self_non_exclusive: bool) -> Self {
        self.self_non_exclusive = self_non_exclusive;
        self
    }

    /// Replaces [`Self::articulation`].
    pub fn with_articulation(mut self, articulation: MidiArticulation) -> Self {
        self.articulation = Some(articulation);
        self
    }
}

#[derive(Default, Debug, Clone, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct MidiInstrument {
    /// Fourteen-bit bank: CC0 occupies bits 7..13 and CC32 bits 0..6.
    pub bank: u16,
    pub program: u8,
    pub drums: bool,
    pub name: String,
    pub regions: Vec<MidiRegion>,
    pub articulation: MidiArticulation,
}

impl MidiInstrument {
    /// Replaces [`Self::bank`].
    pub fn with_bank(mut self, bank: u16) -> Self {
        self.bank = bank;
        self
    }

    /// Replaces [`Self::program`].
    pub fn with_program(mut self, program: u8) -> Self {
        self.program = program;
        self
    }

    /// Replaces [`Self::drums`].
    pub fn with_drums(mut self, drums: bool) -> Self {
        self.drums = drums;
        self
    }

    /// Replaces [`Self::name`].
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// Replaces [`Self::regions`].
    pub fn with_regions(mut self, regions: Vec<MidiRegion>) -> Self {
        self.regions = regions;
        self
    }

    /// Replaces [`Self::articulation`].
    pub fn with_articulation(mut self, articulation: MidiArticulation) -> Self {
        self.articulation = articulation;
        self
    }
}
struct Data {
    samples: Vec<AudioClip>,
    sample_sources: Vec<usize>,
    instruments: Vec<MidiInstrument>,
    decoded_bytes: u64,
    _owner: AudioMemory,
    _storage: MemoryReservation,
}

impl std::fmt::Debug for Data {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Data")
            .field("samples", &self.samples)
            .field("sample_sources", &self.sample_sources)
            .field("instruments", &self.instruments)
            .field("decoded_bytes", &self.decoded_bytes)
            .finish_non_exhaustive()
    }
}

/// What a sample bank holds, without its samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct MidiBankInfo {
    /// PCM shared by sample slots counts once.
    pub decoded_bytes: u64,
    pub sample_count: u32,
    pub instrument_count: u32,
}

#[derive(Debug, Clone)]
pub struct MidiSampleBank(Arc<Data>);

impl MidiSampleBank {
    /// Load DLS Level 1 PCM instruments. This uses the existing WAV decoder;
    /// builds without the `wav` feature return UnsupportedFormat. Unknown
    /// extension chunks and Level 2 paths in hybrid banks are skipped;
    /// instruments without any Level 1 region are rejected.
    pub fn from_dls(memory: &AudioMemory, bytes: &[u8], options: MidiBankOptions) -> Result<Self, AudioError> {
        options.validate()?;
        #[cfg(feature = "wav")]
        {
            dls::parse(memory, bytes, options)
        }
        #[cfg(not(feature = "wav"))]
        {
            let _ = (memory, bytes);
            Err(AudioError::UnsupportedFormat(
                "DLS loading requires the wav feature".into(),
            ))
        }
    }

    /// Validate and own a bank outside the render thread. Instrument regions
    /// may overlap for layering. PCM shared by sample slots is counted once.
    pub fn new(
        memory: &AudioMemory,
        samples: Vec<AudioClip>,
        instruments: Vec<MidiInstrument>,
        options: MidiBankOptions,
    ) -> Result<Self, AudioError> {
        let storage = memory.reserve(AudioMemoryCategory::Dsp, 0)?;
        Self::prepared(memory, samples, instruments, options, storage)
    }

    pub fn info(&self) -> MidiBankInfo {
        MidiBankInfo {
            decoded_bytes: self.0.decoded_bytes,
            sample_count: self.0.samples.len() as u32,
            instrument_count: self.0.instruments.len() as u32,
        }
    }

    pub fn get_sample(&self, index: u32) -> Result<&AudioClip, AudioError> {
        self.samples()
            .get(index as usize)
            .ok_or_else(|| invalid("sample index is outside the bank"))
    }

    /// Instruments are ordered by drums, bank and program.
    pub fn get_instrument(&self, index: u32) -> Result<&MidiInstrument, AudioError> {
        self.instruments()
            .get(index as usize)
            .ok_or_else(|| invalid("instrument index is outside the bank"))
    }

    pub fn find_instrument(&self, bank: u16, program: u8, drums: bool) -> Option<&MidiInstrument> {
        let index = self
            .instruments()
            .binary_search_by_key(&(drums, bank, program), locale)
            .ok()?;
        Some(&self.instruments()[index])
    }

    pub(crate) fn samples(&self) -> &[AudioClip] {
        &self.0.samples
    }

    pub(crate) fn instruments(&self) -> &[MidiInstrument] {
        &self.0.instruments
    }

    pub(crate) fn shares_storage(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn definitions_storage_bytes(
    samples: usize,
    capacity: usize,
    instruments: &[MidiInstrument],
) -> Result<u64, AudioError> {
    let (regions, names) = instruments
        .iter()
        .try_fold((0usize, 0usize), |(regions, names), instrument| {
            Ok::<_, AudioError>((
                regions
                    .checked_add(instrument.regions.capacity())
                    .ok_or_else(|| invalid("sample-bank region capacity overflow"))?,
                names
                    .checked_add(instrument.name.capacity())
                    .ok_or_else(|| invalid("sample-bank name capacity overflow"))?,
            ))
        })?;
    storage_bytes(samples, capacity, regions, names)
}

pub fn storage_bytes(samples: usize, instruments: usize, regions: usize, names: usize) -> Result<u64, AudioError> {
    [
        (samples, size_of::<AudioClip>() + size_of::<usize>()),
        (instruments, size_of::<MidiInstrument>()),
        (regions, size_of::<MidiRegion>()),
        (names, 1),
    ]
    .into_iter()
    .try_fold(arc_storage_bytes::<Data>() as u64, |total, (count, width)| {
        (count as u64)
            .checked_mul(width as u64)
            .and_then(|bytes| total.checked_add(bytes))
            .ok_or_else(|| invalid("sample-bank metadata size overflow"))
    })
}

fn validate_sample(clip: &AudioClip) -> Result<(), AudioError> {
    let AudioClipData::Buffer(data) = acacia_audio_core::engine::clip_data(clip) else {
        return Err(invalid("sample banks require resident PCM"));
    };
    if !acacia_audio_core::engine::load_type_matches_data(clip)
        || clip.sample_rate == 0
        || !(1..=2).contains(&clip.channels)
        || data.is_empty()
        || data.len() % usize::from(clip.channels) != 0
        || (data.len() / usize::from(clip.channels)) as u64 != clip.frames
        || !clip.duration.is_finite()
        || clip.duration < 0.0
    {
        return Err(invalid("sample PCM must have a consistent mono or stereo format"));
    }
    Ok(())
}

fn locale(instrument: &MidiInstrument) -> (bool, u16, u8) {
    (instrument.drums, instrument.bank, instrument.program)
}
fn finite_range(value: f32, low: f32, high: f32) -> bool {
    value.is_finite() && (low..=high).contains(&value)
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "MIDI sample bank",
        reason,
    }
}

#[cfg(test)]
#[path = "tests/bank.rs"]
mod tests;

pub trait MidiSampleBankInternal: Sized {
    fn prepared(
        memory: &AudioMemory,
        samples: Vec<AudioClip>,
        instruments: Vec<MidiInstrument>,
        options: MidiBankOptions,
        storage: MemoryReservation,
    ) -> Result<Self, AudioError>;
}

impl MidiSampleBankInternal for MidiSampleBank {
    fn prepared(
        memory: &AudioMemory,
        samples: Vec<AudioClip>,
        mut instruments: Vec<MidiInstrument>,
        options: MidiBankOptions,
        mut storage: MemoryReservation,
    ) -> Result<Self, AudioError> {
        options.validate()?;
        if samples.is_empty()
            || samples.len() > options.max_samples as usize
            || instruments.is_empty()
            || instruments.len() > options.max_instruments as usize
        {
            return Err(invalid("sample or instrument count is empty or exceeds its budget"));
        }
        storage.grow_to(definitions_storage_bytes(
            samples.capacity(),
            instruments.capacity(),
            &instruments,
        )?)?;
        for clip in &samples {
            validate_sample(clip)?;
        }
        let mut order = DspBuffer::try_from_fn(samples.len(), memory, |index| {
            let AudioClipData::Buffer(data) = acacia_audio_core::engine::clip_data(&samples[index]) else {
                unreachable!()
            };
            Ok((data.as_ptr() as usize, data.len(), index))
        })?;
        order.sort_unstable();
        let mut sample_sources = vec![0; samples.len()];
        let mut previous = None;
        let mut decoded_bytes = 0u64;
        for &(pointer, length, index) in order.iter() {
            if let Some((_, first)) = previous.filter(|(key, _)| *key == (pointer, length)) {
                sample_sources[index] = first;
            } else {
                let clip = &samples[index];
                decoded_bytes = decoded_bytes
                    .checked_add(clip.sample_bytes())
                    .filter(|bytes| *bytes <= u64::from(options.max_decoded_bytes))
                    .ok_or_else(|| invalid("decoded sample-bank memory budget exceeded"))?;
                let AudioClipData::Buffer(data) = acacia_audio_core::engine::clip_data(clip) else {
                    unreachable!()
                };
                if data.iter().any(|value| !value.is_finite()) {
                    return Err(invalid("sample PCM must contain finite samples"));
                }
                sample_sources[index] = index;
                previous = Some(((pointer, length), index));
            }
        }
        drop(order);
        let mut region_count = 0usize;
        for instrument in &instruments {
            if instrument.bank > 16_383
                || instrument.program > 127
                || instrument.name.len() > 4096
                || instrument.regions.is_empty()
            {
                return Err(invalid("invalid instrument locale, name or empty region list"));
            }
            region_count = region_count
                .checked_add(instrument.regions.len())
                .filter(|count| *count <= options.max_regions as usize)
                .ok_or_else(|| invalid("sample-bank region budget exceeded"))?;
            instrument.articulation.validate()?;
            for region in &instrument.regions {
                region.keys.validate()?;
                region.velocities.validate()?;
                let clip = samples
                    .get(region.sample as usize)
                    .ok_or_else(|| invalid("region refers to an unknown sample"))?;
                region.sample_options.validate(clip.frames)?;
                if let Some(articulation) = region.articulation {
                    articulation.validate()?;
                }
            }
        }
        instruments.sort_unstable_by_key(locale);
        if instruments.windows(2).any(|pair| locale(&pair[0]) == locale(&pair[1])) {
            return Err(invalid("instrument bank/program locales must be unique"));
        }
        memory.admit(&samples)?;
        Ok(Self(Arc::new(Data {
            samples,
            sample_sources,
            instruments,
            decoded_bytes,
            _owner: memory.clone(),
            _storage: storage,
        })))
    }
}
