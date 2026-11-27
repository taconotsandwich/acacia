//! The sampler document's panel: its routing, its sampler options, and one
//! instrument and one of its regions at a time.

use acacia_audio_event_model::schema::midi_sampler::MidiSamplerDocument;
use std::str::FromStr;

use acacia_audio::{MidiInstrument, MidiRegion};
use acacia_editor_rs::UiAction;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};

use super::{
    document::MIDI_SAMPLER_DATA_TYPE, document::channels_text, document::loop_text,
    document::new_instrument, document::new_region, document::parse_channels, document::parse_loop,
    document::parse_range, document::parse_samples, document::range_text,
};
use crate::media::controls::not_a_number;
use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::document::{AudioPanel, Diagnostic, PanelHost, action_text};

acacia_editor_rs::package_asset!("media/midi.html");

const NAME: &str = "midi-name";
const BUS: &str = "midi-bus";
const SAMPLES: &str = "midi-samples";
const FILE: &str = "midi-file";
const SEQUENCE: &str = "midi-sequence";
const VOICES: &str = "midi-voices";
const DRUM_CHANNELS: &str = "midi-drum-channels";
const DEVICE_ID: &str = "midi-device-id";
const LOOPING: &str = "midi-looping";
const LOOPING_STATE: &str = "midi-looping-state";

const INSTRUMENT_AT: &str = "midi-instrument-at";
const INSTRUMENT_NEXT: &str = "midi-instrument-next";
const INSTRUMENT_ADD: &str = "midi-instrument-add";
const INSTRUMENT_REMOVE: &str = "midi-instrument-remove";
const INSTRUMENT_NAME: &str = "midi-instrument-name";
const INSTRUMENT_BANK: &str = "midi-instrument-bank";
const INSTRUMENT_PROGRAM: &str = "midi-instrument-program";
const DRUMS: &str = "midi-drums";
const DRUMS_STATE: &str = "midi-drums-state";
const ATTACK: &str = "midi-attack";
const DECAY: &str = "midi-decay";
const SUSTAIN: &str = "midi-sustain";
const RELEASE: &str = "midi-release";

const REGION_AT: &str = "midi-region-at";
const REGION_NEXT: &str = "midi-region-next";
const REGION_ADD: &str = "midi-region-add";
const REGION_REMOVE: &str = "midi-region-remove";
const KEYS: &str = "midi-keys";
const VELOCITIES: &str = "midi-velocities";
const SAMPLE: &str = "midi-sample";
const ROOT: &str = "midi-root";
const TUNE: &str = "midi-tune";
const GAIN: &str = "midi-gain";
const SAMPLE_LOOP: &str = "midi-sample-loop";
const KEY_GROUP: &str = "midi-key-group";

audio_panel! {
    id: "acacia-audio.media.midi-sampler",
    title: "MIDI Sampler",
    data_type: MIDI_SAMPLER_DATA_TYPE,
    document: "package://acacia-audio/media/midi.html",
    landmark: NAME,
    order: 0,
    actions: &[
        NAME, BUS, SAMPLES, FILE, SEQUENCE, VOICES, DRUM_CHANNELS, DEVICE_ID, LOOPING,
        INSTRUMENT_NEXT, INSTRUMENT_ADD, INSTRUMENT_REMOVE, INSTRUMENT_NAME, INSTRUMENT_BANK,
        INSTRUMENT_PROGRAM, DRUMS, ATTACK, DECAY, SUSTAIN, RELEASE,
        REGION_NEXT, REGION_ADD, REGION_REMOVE, KEYS, VELOCITIES, SAMPLE, ROOT, TUNE, GAIN,
        SAMPLE_LOOP, KEY_GROUP,
    ],
    make: || Box::new(MidiSamplerPanel::default()),
}

/// Which instrument and region the fields show.
#[derive(Default)]
struct MidiSamplerPanel {
    instrument: usize,
    region: usize,
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

fn number<T: FromStr>(text: &str) -> Result<T, String> {
    text.trim().parse().map_err(|_| not_a_number(text))
}

impl AudioPanel for MidiSamplerPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let document: MidiSamplerDocument = host.document.read()?;
        self.instrument = self
            .instrument
            .min(document.instruments.len().saturating_sub(1));
        host.set_text(NAME, &document.name)?;
        host.set_text(BUS, &document.bus)?;
        host.set_text(SAMPLES, &document.samples.join(", "))?;
        host.set_text(FILE, document.midi_file.as_deref().unwrap_or_default())?;
        host.set_text(SEQUENCE, &document.sequence.to_string())?;
        host.set_text(VOICES, &document.sampler.max_voices.to_string())?;
        host.set_text(
            DRUM_CHANNELS,
            &channels_text(document.sampler.drum_channels),
        )?;
        host.set_text(DEVICE_ID, &document.sampler.device_id.to_string())?;
        host.set_text(LOOPING_STATE, on_off(document.sampler.looping))?;
        host.set_text(
            INSTRUMENT_AT,
            &position("Instrument", self.instrument, document.instruments.len()),
        )?;
        let instrument = document.instruments.get(self.instrument);
        self.show_instrument(host, instrument)?;
        let regions = instrument.map_or(&[][..], |instrument| &instrument.regions);
        self.region = self.region.min(regions.len().saturating_sub(1));
        host.set_text(REGION_AT, &position("Region", self.region, regions.len()))?;
        self.show_region(host, regions.get(self.region))
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let id = action.authored_id()?;
        if action.event.what() == (UiEventId::Click, UiEventPhase::End) {
            return if self.click(host, id)? {
                self.present(host)
            } else {
                Ok(())
            };
        }
        let Some(text) = action_text(&action)? else {
            return Ok(());
        };
        let (instrument, region) = (self.instrument, self.region);
        match parse_edit(id, &text, instrument, region) {
            Ok(Some(edit)) => host.document.stage(edit),
            Ok(None) => Ok(()),
            Err(message) => {
                host.document.report(Diagnostic::error(Some(id), message));
                Ok(())
            }
        }
    }
}

fn position(what: &str, at: usize, count: usize) -> String {
    if count == 0 {
        format!("No {what} yet.")
    } else {
        format!("{what} {} of {count}", at + 1)
    }
}

impl MidiSamplerPanel {
    fn show_instrument(
        &self,
        host: &PanelHost<'_>,
        instrument: Option<&MidiInstrument>,
    ) -> Result<(), String> {
        let amplitude = instrument.map(|one| one.articulation.amplitude);
        let shown = |value: Option<f32>| value.map_or_else(String::new, |value| value.to_string());
        host.set_text(
            INSTRUMENT_NAME,
            instrument.map_or("", |one| one.name.as_str()),
        )?;
        host.set_text(
            INSTRUMENT_BANK,
            &instrument.map_or_else(String::new, |one| one.bank.to_string()),
        )?;
        host.set_text(
            INSTRUMENT_PROGRAM,
            &instrument.map_or_else(String::new, |one| one.program.to_string()),
        )?;
        host.set_text(DRUMS_STATE, on_off(instrument.is_some_and(|one| one.drums)))?;
        host.set_text(ATTACK, &shown(amplitude.map(|one| one.attack_seconds)))?;
        host.set_text(DECAY, &shown(amplitude.map(|one| one.decay_seconds)))?;
        host.set_text(SUSTAIN, &shown(amplitude.map(|one| one.sustain)))?;
        host.set_text(RELEASE, &shown(amplitude.map(|one| one.release_seconds)))
    }

    fn show_region(&self, host: &PanelHost<'_>, region: Option<&MidiRegion>) -> Result<(), String> {
        let options = region.map(|one| one.sample_options);
        let shown = |value: Option<String>| value.unwrap_or_default();
        host.set_text(KEYS, &shown(region.map(|one| range_text(one.keys))))?;
        host.set_text(
            VELOCITIES,
            &shown(region.map(|one| range_text(one.velocities))),
        )?;
        host.set_text(SAMPLE, &shown(region.map(|one| one.sample.to_string())))?;
        host.set_text(ROOT, &shown(options.map(|one| one.root_key.to_string())))?;
        host.set_text(
            TUNE,
            &shown(options.map(|one| one.fine_tune_cents.to_string())),
        )?;
        host.set_text(GAIN, &shown(options.map(|one| one.gain_db.to_string())))?;
        host.set_text(
            SAMPLE_LOOP,
            &shown(options.map(|one| loop_text(one.loop_region))),
        )?;
        host.set_text(
            KEY_GROUP,
            &shown(region.map(|one| one.key_group.to_string())),
        )
    }

    /// Whether the click changed what the fields show.
    fn click(&mut self, host: &mut PanelHost<'_>, id: &str) -> Result<bool, String> {
        let document: MidiSamplerDocument = host.document.read()?;
        let (at, region) = (self.instrument, self.region);
        let regions = document
            .instruments
            .get(at)
            .map_or(0, |instrument| instrument.regions.len());
        match id {
            LOOPING => host.document.stage(|document: &mut MidiSamplerDocument| {
                document.sampler.looping = !document.sampler.looping;
            })?,
            INSTRUMENT_NEXT => {
                self.instrument = next_of(at, document.instruments.len());
                self.region = 0;
            }
            INSTRUMENT_ADD => {
                let program = free_program(&document);
                host.document
                    .stage(move |document: &mut MidiSamplerDocument| {
                        document.instruments.push(new_instrument(program));
                    })?;
                self.instrument = document.instruments.len();
                self.region = 0;
            }
            INSTRUMENT_REMOVE if at < document.instruments.len() => {
                host.document
                    .stage(move |document: &mut MidiSamplerDocument| {
                        document.instruments.remove(at);
                    })?;
                self.region = 0;
            }
            DRUMS => host
                .document
                .stage(move |document: &mut MidiSamplerDocument| {
                    if let Some(instrument) = document.instruments.get_mut(at) {
                        instrument.drums = !instrument.drums;
                    }
                })?,
            REGION_NEXT => self.region = next_of(region, regions),
            REGION_ADD => {
                host.document
                    .stage(move |document: &mut MidiSamplerDocument| {
                        if let Some(instrument) = document.instruments.get_mut(at) {
                            instrument.regions.push(new_region());
                        }
                    })?;
                self.region = regions;
            }
            REGION_REMOVE if region < regions => {
                host.document
                    .stage(move |document: &mut MidiSamplerDocument| {
                        if let Some(instrument) = document.instruments.get_mut(at) {
                            instrument.regions.remove(region);
                        }
                    })?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

fn next_of(at: usize, count: usize) -> usize {
    (at + 1).checked_rem(count).unwrap_or(0)
}

/// The lowest program no melodic instrument of the first bank has yet.
fn free_program(document: &MidiSamplerDocument) -> u8 {
    (0..=127)
        .find(|program| {
            !document
                .instruments
                .iter()
                .any(|one| one.bank == 0 && !one.drums && one.program == *program)
        })
        .unwrap_or(0)
}

type Edit = Box<dyn FnOnce(&mut MidiSamplerDocument)>;

fn on_instrument(at: usize, edit: impl FnOnce(&mut MidiInstrument) + 'static) -> Option<Edit> {
    Some(Box::new(move |document| {
        if let Some(instrument) = document.instruments.get_mut(at) {
            edit(instrument);
        }
    }))
}

fn on_region(
    at: usize,
    region: usize,
    edit: impl FnOnce(&mut MidiRegion) + 'static,
) -> Option<Edit> {
    on_instrument(at, move |instrument| {
        if let Some(region) = instrument.regions.get_mut(region) {
            edit(region);
        }
    })
}

/// What typing `text` into the field `id` does to the document.
pub(super) fn parse_edit(
    id: &str,
    text: &str,
    at: usize,
    region: usize,
) -> Result<Option<Edit>, String> {
    let owned = text.trim().to_owned();
    Ok(match id {
        NAME => Some(Box::new(move |document| document.name = owned)),
        BUS => Some(Box::new(move |document| document.bus = owned)),
        SAMPLES => {
            let samples = parse_samples(text);
            Some(Box::new(move |document| document.samples = samples))
        }
        FILE => Some(Box::new(move |document| {
            document.midi_file = (!owned.is_empty()).then_some(owned);
        })),
        SEQUENCE => {
            let sequence = number(text)?;
            Some(Box::new(move |document| document.sequence = sequence))
        }
        VOICES => {
            let voices = number(text)?;
            Some(Box::new(move |document| {
                document.sampler.max_voices = voices
            }))
        }
        DRUM_CHANNELS => {
            let channels = parse_channels(text)?;
            Some(Box::new(move |document| {
                document.sampler.drum_channels = channels
            }))
        }
        DEVICE_ID => {
            let device = number(text)?;
            Some(Box::new(move |document| {
                document.sampler.device_id = device
            }))
        }
        INSTRUMENT_NAME => on_instrument(at, move |one| one.name = owned),
        INSTRUMENT_BANK => {
            let bank = number(text)?;
            on_instrument(at, move |one| one.bank = bank)
        }
        INSTRUMENT_PROGRAM => {
            let program = number(text)?;
            on_instrument(at, move |one| one.program = program)
        }
        ATTACK => {
            let seconds = number(text)?;
            on_instrument(at, move |one| {
                one.articulation.amplitude.attack_seconds = seconds;
            })
        }
        DECAY => {
            let seconds = number(text)?;
            on_instrument(at, move |one| {
                one.articulation.amplitude.decay_seconds = seconds;
            })
        }
        SUSTAIN => {
            let level = number(text)?;
            on_instrument(at, move |one| one.articulation.amplitude.sustain = level)
        }
        RELEASE => {
            let seconds = number(text)?;
            on_instrument(at, move |one| {
                one.articulation.amplitude.release_seconds = seconds;
            })
        }
        KEYS => {
            let keys = parse_range(text)?;
            on_region(at, region, move |one| one.keys = keys)
        }
        VELOCITIES => {
            let velocities = parse_range(text)?;
            on_region(at, region, move |one| one.velocities = velocities)
        }
        SAMPLE => {
            let sample = number(text)?;
            on_region(at, region, move |one| one.sample = sample)
        }
        ROOT => {
            let root = number(text)?;
            on_region(at, region, move |one| one.sample_options.root_key = root)
        }
        TUNE => {
            let cents = number(text)?;
            on_region(at, region, move |one| {
                one.sample_options.fine_tune_cents = cents;
            })
        }
        GAIN => {
            let gain = number(text)?;
            on_region(at, region, move |one| one.sample_options.gain_db = gain)
        }
        SAMPLE_LOOP => {
            let sample_loop = parse_loop(text)?;
            on_region(at, region, move |one| {
                one.sample_options.loop_region = sample_loop;
            })
        }
        KEY_GROUP => {
            let group = number(text)?;
            on_region(at, region, move |one| one.key_group = group)
        }
        _ => None,
    })
}
