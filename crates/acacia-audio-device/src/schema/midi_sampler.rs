//! The MIDI sampler document: a standard typed asset that holds the runtime's
//! own bank and sampler types, with its samples and MIDI file as asset
//! references.

use acacia_binary::Value;
use acacia_core::{Asset, Resource};
use serde::{Deserialize, Serialize};

use acacia_audio_core::{AudioClip, AudioError, AudioMemory};
use acacia_audio_core::{validation::invalid, validation::non_empty};
use acacia_audio_mixer::event::automation::MASTER_BUS;
use acacia_audio_mixer::{
    midi::bank::MidiBankOptions, midi::bank::MidiInstrument, midi::bank::MidiSampleBank,
    midi::sampler::MidiSamplerOptions,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MidiSamplerDocument {
    pub name: String,
    #[serde(default = "master")]
    pub bus: String,
    /// What a region's `sample` counts into, as asset references.
    #[serde(default)]
    pub samples: Vec<String>,
    /// A file to play instead of waiting for messages, as an asset reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi_file: Option<String>,
    /// Which sequence of the file.
    #[serde(default)]
    pub sequence: u16,
    #[serde(default)]
    pub sampler: MidiSamplerOptions,
    #[serde(default)]
    pub instruments: Vec<MidiInstrument>,
}

fn master() -> String {
    MASTER_BUS.to_owned()
}

impl Resource for MidiSamplerDocument {}

impl Asset for MidiSamplerDocument {
    const TYPE_NAME: &'static str = "acacia.audio.midisampler";
}

impl MidiSamplerDocument {
    /// Build a document from its decoded `.acaciadata` value.
    pub fn from_value(value: Value) -> Result<Self, AudioError> {
        let document: Self =
            acacia_binary::from_value(value).map_err(|error| invalid(error.to_string()))?;
        document.validate()?;
        Ok(document)
    }

    /// What the runtime would refuse about the sampler, short of its PCM: every
    /// bank and sampler rule holds to one silent frame per sample, with the
    /// loops left for the load that has the real length to hold them to.
    pub fn validate(&self) -> Result<(), AudioError> {
        non_empty("name", &self.name)?;
        non_empty("bus", &self.bus)?;
        self.sampler
            .validate()
            .map_err(|error| invalid(format!("sampler: {error}")))?;
        if self.sampler.looping && self.midi_file.is_none() {
            return Err(invalid(
                "sampler.looping: only a MIDI file can loop; give the sampler one, or turn \
                 looping off",
            ));
        }
        let stand_ins = vec![
            AudioClip::buffered(vec![0.0].into(), 48_000, 1, 1, 1.0 / 48_000.0);
            self.samples.len().max(1)
        ];
        let mut instruments = self.instruments.clone();
        for region in instruments.iter_mut().flat_map(|one| &mut one.regions) {
            region.sample_options.loop_region = None;
        }
        MidiSampleBank::new(
            &AudioMemory::default(),
            stand_ins,
            instruments,
            MidiBankOptions::default(),
        )
        .map(drop)
        .map_err(|error| invalid(format!("instruments: {error}")))
    }

    /// The asset references it holds: its samples and its MIDI file.
    pub fn asset_references_mut(&mut self) -> Vec<&mut String> {
        self.samples
            .iter_mut()
            .chain(self.midi_file.as_mut())
            .collect()
    }
}
