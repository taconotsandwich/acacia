//! The sampler document, acacia-audio's `MidiSamplerDocument`: a standard
//! typed asset that holds the runtime's own bank and sampler types, with its
//! samples and MIDI file as asset references.

use acacia_audio_event_model::schema::midi_sampler::MidiSamplerDocument;
use acacia_audio_mixer::event::automation::MASTER_BUS;

use acacia_audio::{
    MidiArticulation, MidiInstrument, MidiKeyRange, MidiRegion, MidiSampleLoop, MidiSamplerOptions,
};

use acacia_audio_session_editor::document::{
    Diagnostic, asset_reference_diagnostics, bus_reference_diagnostics, parse_document,
};
use acacia_audio_session_editor::document_check;

pub const MIDI_SAMPLER_DATA_TYPE: &str = "acacia.audio.midisampler";

const CHANNELS: u16 = 16;

document_check!(MIDI_SAMPLER_DATA_TYPE, check_sampler);

/// The text of a new sampler named `name`: one instrument over every key,
/// waiting for its first sample.
pub fn sampler_template(name: &str) -> String {
    let document = MidiSamplerDocument {
        name: name.to_owned(),
        bus: MASTER_BUS.to_owned(),
        samples: Vec::new(),
        midi_file: None,
        sequence: 0,
        sampler: MidiSamplerOptions::default(),
        instruments: vec![new_instrument(0)],
    };
    let body = toml::to_string(&document).expect("a sampler document always serializes");
    format!("type = \"{MIDI_SAMPLER_DATA_TYPE}\"\n{body}")
}

pub(super) fn new_instrument(program: u8) -> MidiInstrument {
    MidiInstrument {
        bank: 0,
        program,
        drums: false,
        name: format!("Program {program}"),
        regions: vec![new_region()],
        articulation: MidiArticulation::default(),
    }
}

pub(super) fn new_region() -> MidiRegion {
    MidiRegion {
        keys: MidiKeyRange::default(),
        velocities: MidiKeyRange::default(),
        sample: 0,
        sample_options: Default::default(),
        key_group: 0,
        self_non_exclusive: false,
        articulation: None,
    }
}

fn check_sampler(text: &str) -> Vec<Diagnostic> {
    let document: MidiSamplerDocument = match parse_document(text) {
        Ok(document) => document,
        Err(diagnostic) => return vec![diagnostic],
    };
    let mut found = definition_diagnostics(&document);
    found.extend(asset_reference_diagnostics(
        document
            .samples
            .iter()
            .chain(&document.midi_file)
            .map(String::as_str),
    ));
    found.extend(bus_reference_diagnostics("bus", [document.bus.as_str()]));
    found
}

/// What the runtime would refuse about the document, by the document's own
/// validate, which import and the runtime loader hold it to as well, and a
/// warning for a sampler that cannot play yet.
pub(super) fn definition_diagnostics(document: &MidiSamplerDocument) -> Vec<Diagnostic> {
    let mut found = Vec::new();
    if let Err(error) = document.validate() {
        found.push(Diagnostic::error(None, error.to_string()));
    }
    if document.samples.is_empty() {
        found.push(Diagnostic::warning(
            Some("samples"),
            "The sampler has no samples, so it cannot play yet.",
        ));
    }
    found
}

/// The channels of a mask as `10, 11`, counted from one as a musician does.
pub(super) fn channels_text(mask: u16) -> String {
    (0..CHANNELS)
        .filter(|channel| mask & (1 << channel) != 0)
        .map(|channel| (channel + 1).to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn parse_channels(text: &str) -> Result<u16, String> {
    let mut mask = 0;
    for channel in text.split(',').map(str::trim).filter(|one| !one.is_empty()) {
        let bit = channel
            .parse::<u16>()
            .ok()
            .filter(|channel| (1..=CHANNELS).contains(channel))
            .ok_or_else(|| format!("'{channel}' is not a channel from 1 to {CHANNELS}."))?;
        mask |= 1 << (bit - 1);
    }
    Ok(mask)
}

/// `60-72`, the form a key or velocity range is shown and taken in.
pub(super) fn range_text(range: MidiKeyRange) -> String {
    format!("{}-{}", range.low, range.high)
}

pub(super) fn parse_range(text: &str) -> Result<MidiKeyRange, String> {
    let (low, high) = text.split_once('-').unwrap_or((text, text));
    let refused = || format!("'{text}' is not a range such as 60-72 from 0 to 127.");
    let low = low.trim().parse::<u8>().map_err(|_| refused())?;
    let high = high.trim().parse::<u8>().map_err(|_| refused())?;
    if low > high || high > 127 {
        return Err(refused());
    }
    Ok(MidiKeyRange { low, high })
}

/// `0, 256`, the first frame and the length, or nothing for a sample that
/// plays once.
pub(super) fn loop_text(region: Option<MidiSampleLoop>) -> String {
    region.map_or_else(String::new, |region| {
        format!("{}, {}", region.start_frame, region.length_frames)
    })
}

pub(super) fn parse_loop(text: &str) -> Result<Option<MidiSampleLoop>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let refused = || format!("'{text}' is not a first frame and a length, such as 0, 256.");
    let (start, length) = text.split_once(',').ok_or_else(refused)?;
    Ok(Some(MidiSampleLoop {
        start_frame: start.trim().parse().map_err(|_| refused())?,
        length_frames: length.trim().parse().map_err(|_| refused())?,
    }))
}

/// `project://a.wav, project://b.wav`, the form the samples field takes.
pub(super) fn parse_samples(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|one| !one.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}
