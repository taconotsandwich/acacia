use acacia_audio_event_model::schema::midi_sampler::MidiSamplerDocument;
use std::path::PathBuf;

use acacia_audio::{MidiInstrument, MidiSampleLoop};

use super::rig::MidiLoad;
use super::{document::new_instrument, document::sampler_template};
use acacia_audio_session_editor::document::parse_document;

pub(super) const RATE: u32 = 48_000;
pub(super) const FRAMES: u32 = 4_800;

/// A mono 16-bit file at one steady level.
pub(super) fn wav(level: f32) -> Vec<u8> {
    let data = FRAMES * 2;
    let mut bytes = Vec::with_capacity(44 + data as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&RATE.to_le_bytes());
    bytes.extend_from_slice(&(RATE * 2).to_le_bytes());
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    let sample = (level * 32_767.0) as i16;
    for _ in 0..FRAMES {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

/// The instrument for `program` on sample `sample`, held for as long as a note.
pub(super) fn held(program: u8, sample: u32) -> MidiInstrument {
    let mut instrument = new_instrument(program);
    let region = &mut instrument.regions[0];
    region.sample = sample;
    region.sample_options.loop_region = Some(MidiSampleLoop {
        start_frame: 0,
        length_frames: u64::from(FRAMES),
    });
    instrument
}

pub(super) fn load(samples: Vec<PathBuf>, instruments: Vec<MidiInstrument>) -> MidiLoad {
    let document: MidiSamplerDocument = parse_document(&sampler_template("Test")).unwrap();
    MidiLoad {
        document: MidiSamplerDocument {
            samples: samples
                .iter()
                .map(|file| file.display().to_string())
                .collect(),
            instruments,
            ..document
        },
        samples,
        midi_file: None,
        mixer: String::new(),
    }
}
