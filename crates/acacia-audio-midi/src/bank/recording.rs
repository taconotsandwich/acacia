use super::*;
use acacia_audio_core::AudioClipMetadataInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
use serde::{Deserialize, Serialize, Serializer, ser::SerializeSeq};
test_access! {

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct RecordedBank<S = Vec<RecordedSample>, I = Vec<MidiInstrument>> {
    pub samples: S,
    pub instruments: I,
}
}
test_access! {


#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct RecordedSample<S = Vec<f32>> {
    pub sample_rate: u32,
    pub channels: u16,
    pub shared: Option<usize>,
    pub samples: S,
}
}

test_access! {

pub(crate) type BorrowedBank<'a> = RecordedBank<BorrowedSamples<'a>, &'a [MidiInstrument]>;
}
test_access! {


pub(crate) struct BorrowedSamples<'a> {
    bank: &'a MidiSampleBank,
    include_pcm: bool,
}
}

impl Serialize for BorrowedSamples<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.bank.samples().len()))?;
        for (index, clip) in self.bank.samples().iter().enumerate() {
            let AudioClipData::Buffer(data) = &clip.data else {
                unreachable!("validated resident bank");
            };
            let source = self.bank.0.sample_sources[index];
            sequence.serialize_element(&RecordedSample {
                sample_rate: clip.sample_rate,
                channels: clip.channels,
                shared: (source != index).then_some(source),
                samples: if self.include_pcm && source == index {
                    data.as_ref()
                } else {
                    &[]
                },
            })?;
        }
        sequence.end()
    }
}

impl<'a> BorrowedBank<'a> {
    test_access! {
        pub(crate) fn capture(bank: &'a MidiSampleBank) -> Self {
            Self {
                samples: BorrowedSamples {
                    bank,
                    include_pcm: true,
                },
                instruments: bank.instruments(),
            }
        }
    }

    pub(crate) fn without_pcm(&mut self) {
        self.samples.include_pcm = false;
    }
}

impl RecordedBank {
    pub(crate) fn restore_pcm(&mut self, bank: &MidiSampleBank) -> bool {
        if self.samples.len() != bank.samples().len() {
            return false;
        }
        for (index, (saved, clip)) in self.samples.iter_mut().zip(bank.samples()).enumerate() {
            let source = bank.0.sample_sources[index];
            if !saved.samples.is_empty()
                || saved.shared != (source != index).then_some(source)
                || saved.channels != clip.channels
                || saved.sample_rate != clip.sample_rate
            {
                return false;
            }
            if source == index {
                let AudioClipData::Buffer(data) = &clip.data else {
                    return false;
                };
                saved.samples = data.to_vec();
            }
        }
        true
    }
    test_access! {

        pub(crate) fn prepare(self, memory: &AudioMemory) -> Result<MidiSampleBank, AudioError> {
            let limits = MidiBankOptions {
                max_file_bytes: 536_870_912,
                max_decoded_bytes: 536_870_912,
                max_samples: 65_536,
                max_instruments: 16_384,
                max_regions: 262_144,
            };
            if self.samples.len() > limits.max_samples as usize {
                return Err(invalid("recorded bank has too many samples"));
            }
            let storage = memory.reserve(
                AudioMemoryCategory::Dsp,
                definitions_storage_bytes(
                    self.samples.len(),
                    self.instruments.capacity(),
                    &self.instruments,
                )?,
            )?;
            let mut samples: Vec<AudioClip> = Vec::with_capacity(self.samples.len());
            let mut decoded = 0u64;
            for saved in self.samples {
                if saved.sample_rate == 0 || !(1..=2).contains(&saved.channels) {
                    return Err(invalid("invalid recorded sample format"));
                }
                let make = |data: Arc<[f32]>| {
                    let frames = data.len() as u64 / u64::from(saved.channels);
                    Ok(AudioClip {
                        metadata: acacia_audio_core::AudioClipMetadata::prepared_default(memory)?,
                        load_type: acacia_audio_core::AudioClipLoadType::Buffer,
                        data: AudioClipData::Buffer(data),
                        sample_rate: saved.sample_rate,
                        channels: saved.channels,
                        frames,
                        duration: frames as f64 / f64::from(saved.sample_rate),
                    })
                };
                let clip = if let Some(shared) = saved.shared {
                    if !saved.samples.is_empty() {
                        return Err(invalid("shared sample also contains PCM"));
                    }
                    let Some(AudioClip {
                        data: AudioClipData::Buffer(data),
                        ..
                    }) = samples.get(shared)
                    else {
                        return Err(invalid("shared sample must refer to an earlier sample"));
                    };
                    make(Arc::clone(data))?
                } else {
                    decoded = decoded
                        .checked_add(saved.samples.len() as u64 * 4)
                        .filter(|bytes| *bytes <= u64::from(limits.max_decoded_bytes))
                        .ok_or_else(|| invalid("decoded sample-bank memory budget exceeded"))?;
                    let working = (saved.samples.capacity() as u64 + saved.samples.len() as u64) * 4;
                    memory.allocate_clip(working, None, || make(Arc::from(saved.samples)))?
                };
                samples.push(clip);
            }
            MidiSampleBank::prepared(memory, samples, self.instruments, limits, storage)
        }
    }
}
