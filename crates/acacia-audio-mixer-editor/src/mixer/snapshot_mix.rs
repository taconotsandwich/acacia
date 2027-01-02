//! A snapshot's entries against the project's mixer, and what the runtime makes
//! of them. Blending is the runtime's: an audition renders the real mix through
//! the current mixer, and never works out a weighted sum here.

use acacia_audio::engine::AudioClipInternal;
use acacia_audio::engine::Validate;
use acacia_audio_mixer::event::automation::MASTER_BUS;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use std::f32::consts::TAU;

use acacia_app::App;
use acacia_audio::{
    Audio, AudioClip, AudioFade, AudioMixer, AudioPlayOptions, AudioPlugin, AudioSnapshot, AudioSpeakerLayout,
    engine::AudioState,
};
use acacia_loader::AssetLoaderPlugin;

use acacia_audio_session_editor::document::{document_table, merge_document};

use super::error::MixerDocumentError;
use super::rack::{bus_chain, descriptor, editable_kind, parameter_value};
use acacia_audio_session_editor::catalog::load_mixer;

/// `text` with `edit` made to its snapshot. Only what `edit` changes reaches
/// the text, so comments and keys the model does not hold stay.
fn edited(text: &str, edit: impl FnOnce(&mut AudioSnapshot)) -> Result<String, MixerDocumentError> {
    let mut snapshot: AudioSnapshot = toml::from_str(text)?;
    let before = document_table(&snapshot)?;
    edit(&mut snapshot);
    snapshot.validate()?;
    let after = document_table(&snapshot)?;
    Ok(merge_document(text, &before, &after)?)
}

/// Offset `bus` by `volume_db`, replacing what the snapshot gave it. The mixer
/// must declare the bus.
pub fn plan_set_bus_volume(text: &str, mixer: &str, bus: &str, volume_db: f32) -> Result<String, MixerDocumentError> {
    if bus != MASTER_BUS {
        bus_chain(mixer, bus)?;
    }
    edited(text, |snapshot| {
        match snapshot.bus_volumes.iter_mut().find(|(name, _)| name == bus) {
            Some(entry) => entry.1 = volume_db,
            None => snapshot.bus_volumes.push((bus.to_string(), volume_db)),
        }
    })
}

pub fn plan_remove_bus_volume(text: &str, index: usize) -> Result<String, MixerDocumentError> {
    let snapshot: AudioSnapshot = toml::from_str(text)?;
    if index >= snapshot.bus_volumes.len() {
        return Err(MixerDocumentError::MissingBusVolume { index });
    }
    edited(text, |snapshot| {
        snapshot.bus_volumes.remove(index);
    })
}

/// Hold the descriptor `parameter` of the effect in `slot` of the chain of
/// `bus` at `value`, replacing what the snapshot gave it. The mixer's chain says
/// which effect that is, and the descriptor which values it takes.
pub fn plan_set_effect_value(
    text: &str,
    mixer: &str,
    bus: &str,
    slot: usize,
    parameter: &str,
    value: f64,
) -> Result<String, MixerDocumentError> {
    let chain = bus_chain(mixer, bus)?;
    let effect = chain
        .effects
        .get(slot)
        .ok_or_else(|| MixerDocumentError::MissingBusEffect {
            bus: bus.to_owned(),
            slot,
        })?;
    let kind = editable_kind(effect, slot)?;
    let param = descriptor(kind, parameter)?;
    let number = acacia_audio_effects::engine::float_value(&parameter_value(param, value)?).ok_or_else(|| {
        MixerDocumentError::NonFloatParameter {
            name: parameter.to_owned(),
        }
    })?;
    let index = acacia_audio_effects::engine::effect_params(kind)
        .iter()
        .position(|other| other.name == param.name)
        .and_then(|index| u8::try_from(index).ok())
        .ok_or_else(|| MixerDocumentError::ParameterIndexOverflow {
            name: parameter.to_owned(),
        })?;
    let slot = u8::try_from(slot).map_err(|_| MixerDocumentError::MissingBusEffect {
        bus: bus.to_owned(),
        slot,
    })?;
    edited(text, |snapshot| {
        match snapshot
            .effect_params
            .iter_mut()
            .find(|entry| entry.0 == bus && entry.1 == slot && entry.2 == index)
        {
            Some(entry) => entry.3 = number,
            None => snapshot.effect_params.push((bus.to_string(), slot, index, number)),
        }
    })
}

pub fn plan_remove_effect_value(text: &str, index: usize) -> Result<String, MixerDocumentError> {
    let snapshot: AudioSnapshot = toml::from_str(text)?;
    if index >= snapshot.effect_params.len() {
        return Err(MixerDocumentError::MissingEffectValue { index });
    }
    edited(text, |snapshot| {
        snapshot.effect_params.remove(index);
    })
}

/// What an effect value's numbers name in the mixer, or why they name nothing:
/// such an entry stays as written, and the runtime will refuse it.
fn effect_entry_name(mixer: &str, bus: &str, slot: u8, index: u8) -> String {
    let named = || -> Result<String, String> {
        let chain = bus_chain(mixer, bus).map_err(|error| error.to_string())?;
        let slot = usize::from(slot);
        let effect = chain
            .effects
            .get(slot)
            .ok_or_else(|| format!("{bus} has no effect {slot}"))?;
        let kind = editable_kind(effect, slot).map_err(|error| error.to_string())?;
        let param = acacia_audio_effects::engine::effect_params(kind)
            .get(usize::from(index))
            .ok_or_else(|| {
                format!(
                    "{} has no parameter {index}",
                    acacia_audio_effects::engine::effect_name(kind)
                )
            })?;
        Ok(format!(
            "{} {}",
            acacia_audio_effects::engine::effect_name(kind),
            param.name
        ))
    };
    named().unwrap_or_else(|problem| format!("parameter {index}, kept as written: {problem}"))
}

/// The snapshot's entries, each with the position its removal takes.
pub fn entries_text(text: &str, mixer: &str) -> Result<String, MixerDocumentError> {
    let snapshot: AudioSnapshot = toml::from_str(text)?;
    let mut lines = vec![format!(
        "Fades in over {} s, out over {} s.",
        snapshot.fade_in_seconds, snapshot.fade_out_seconds
    )];
    if snapshot.bus_volumes.is_empty() {
        lines.push("No bus volumes.".to_string());
    }
    for (index, (bus, volume_db)) in snapshot.bus_volumes.iter().enumerate() {
        let declared = bus == MASTER_BUS || bus_chain(mixer, bus).is_ok();
        let lacking = if declared {
            ""
        } else {
            " (kept as written: the mixer declares no such bus)"
        };
        lines.push(format!("Volume {index}: {bus} {volume_db} dB{lacking}"));
    }
    if snapshot.effect_params.is_empty() {
        lines.push("No effect values.".to_string());
    }
    for (position, (bus, slot, index, value)) in snapshot.effect_params.iter().enumerate() {
        let name = effect_entry_name(mixer, bus, *slot, *index);
        lines.push(format!("Effect {position}: {bus} effect {slot}, {name} = {value}"));
    }
    Ok(lines.join("\n"))
}

/// A snapshot at the weight an audition holds it at. A weight is the state of an
/// activation, which the snapshot's file has no key for.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub snapshot: AudioSnapshot,
    pub weight: f32,
}

/// What the layers did to one bus, against the mixer without them.
#[derive(Clone, Debug, PartialEq)]
pub struct BusChange {
    pub bus: String,
    /// `None` when the mixer lets nothing of this bus out to measure.
    pub db: Option<f32>,
}

/// The audition tone: whole periods fit a block, so a block's level is steady.
const RATE: u32 = 48_000;
const BLOCK: usize = 128;
/// How long the fades run before the level is read: long enough that the fade's
/// progress across the last block is far below what the page shows.
const BLOCKS: usize = 800;

fn tone() -> AudioClip {
    let samples: Vec<f32> = (0..BLOCK)
        .map(|frame| (TAU * frame as f32 / BLOCK as f32).sin())
        .collect();
    AudioClip::buffered(samples.into(), RATE, 1, BLOCK as u64, BLOCK as f64 / f64::from(RATE))
}

/// The level leaving the mixer with the tone on `bus` and `layers` held at
/// their weights: a fade of `reached / weight` is at that weight at `reached`.
fn measure(app: &mut App, bus: &str, layers: &[Layer]) -> Result<f32, MixerDocumentError> {
    let reached = (BLOCKS * BLOCK) as f32 / RATE as f32;
    let id = {
        let mut mixer = app.world.resource_mut::<AudioMixer>();
        for layer in layers {
            mixer.register_snapshot(&layer.snapshot)?;
            mixer.activate_snapshot(&layer.snapshot.name, AudioFade::linear(reached / layer.weight))?;
        }
        mixer
            .find_bus(bus)
            .ok_or_else(|| MixerDocumentError::MissingBus { bus: bus.to_owned() })?
    };
    let options = AudioPlayOptions {
        bus: id,
        volume: 1.0,
        looping: true,
        ..Default::default()
    };
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>()).play(&tone(), &options)?;
    let mut block = Vec::new();
    for _ in 0..BLOCKS {
        app.world.resource_mut::<AudioMixer>().update_snapshots()?;
        block = AudioState::of(&app.world.resource::<Audio>()).render(BLOCK)?;
    }
    let energy: f32 = block.iter().map(|sample| sample * sample).sum();
    Ok((energy / BLOCK as f32).sqrt())
}

/// Render `mixer` as a game would, mono at the audition's rate.
fn level(mixer: &str, bus: &str, layers: &[Layer]) -> Result<f32, MixerDocumentError> {
    let mut config = load_mixer(mixer)?;
    config.mix_layout = Some(AudioSpeakerLayout::mono());
    config.sample_rate = RATE;
    config.buffer_size = BLOCK as u32;
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(config);
    app.add_plugin(AudioPlugin::without_output());
    let level = measure(&mut app, bus, layers);
    let _ = app.shutdown();
    level
}

/// Each bus an entry of `layers` names, in the order they name it, measured
/// through the mixer with and without them.
pub fn audition(mixer: &str, layers: &[Layer]) -> Result<Vec<BusChange>, MixerDocumentError> {
    if let Some(layer) = layers.iter().find(|layer| !(layer.weight > 0.0 && layer.weight <= 1.0)) {
        return Err(MixerDocumentError::InvalidAuditionWeight { weight: layer.weight });
    }
    let mut buses: Vec<&str> = Vec::new();
    for layer in layers {
        let named = layer.snapshot.bus_volumes.iter().map(|(bus, _)| bus);
        let held = layer.snapshot.effect_params.iter().map(|entry| &entry.0);
        for bus in named.chain(held) {
            if !buses.contains(&bus.as_str()) {
                buses.push(bus);
            }
        }
    }
    if buses.is_empty() {
        return Err(MixerDocumentError::EmptyAudition);
    }
    buses
        .into_iter()
        .map(|bus| {
            let dry = level(mixer, bus, &[])?;
            let wet = level(mixer, bus, layers)?;
            let db = (dry > 1.0e-6 && wet > 0.0).then(|| 20.0 * (wet / dry).log10());
            Ok(BusChange {
                bus: bus.to_string(),
                db,
            })
        })
        .collect()
}

/// What the page shows of an audition.
pub fn audition_text(changes: &[BusChange]) -> String {
    changes
        .iter()
        .map(|change| match change.db {
            Some(db) => format!("{}: {db:+.2} dB", change.bus),
            None => format!("{}: nothing to measure", change.bus),
        })
        .collect::<Vec<_>>()
        .join("\n")
}
