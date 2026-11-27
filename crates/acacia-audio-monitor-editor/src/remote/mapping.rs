//! Which runtime edits have a home in the project, and where. A target holds
//! only what the project itself names: no bus id, effect slot, voice or event
//! handle fits in one, so none can outlive the run that handed it out.

use acacia_audio::HdrConfig;
use acacia_audio::{
    AudioEventId, AudioEventInspection, AudioInspection, AudioLiveEdit, BusId, DspEffectKind,
    DspValue, EffectHandle, EffectTarget, ParameterKind, SendTap,
};
use serde_json::Value;

use acacia_audio_mixer_editor::mixer::{ParamPlace, param_place};

use super::controls::gain_db;

/// The file a target lives in.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RemoteHome {
    /// The project's mixer settings.
    Mixer,
    /// The asset with this id.
    Asset(String),
}

/// One place in the project a runtime edit can be saved to.
#[derive(Clone, Debug, PartialEq)]
pub enum RemoteTarget {
    BusVolume {
        bus: String,
    },
    VcaVolume {
        vca: String,
    },
    Send {
        source: String,
        target: String,
        tap: SendTap,
    },
    /// A value of the effect at `position` in the chain of `bus`, which `chain`
    /// spells out: a position means nothing in a chain of another shape.
    EffectParameter {
        bus: String,
        chain: Vec<DspEffectKind>,
        position: usize,
        name: String,
    },
    BusWindow {
        bus: String,
    },
    SecondaryVolume {
        name: String,
    },
    /// The default of a parameter of the event asset `asset`, which plays as
    /// `event`.
    EventParameter {
        asset: String,
        event: String,
        parameter: String,
    },
    /// The default of a global parameter the mixer's bus table declares.
    GlobalParameter {
        name: String,
    },
}

impl RemoteTarget {
    pub fn home(&self) -> RemoteHome {
        match self {
            Self::EventParameter { asset, .. } => RemoteHome::Asset(asset.clone()),
            _ => RemoteHome::Mixer,
        }
    }

    /// What the target is, in words.
    pub fn text(&self) -> String {
        match self {
            Self::BusVolume { bus } => format!("bus {bus} volume"),
            Self::VcaVolume { vca } => format!("VCA {vca} volume"),
            Self::Send {
                source,
                target,
                tap,
            } => format!("send {source} > {target} {tap:?}"),
            Self::EffectParameter {
                bus,
                chain,
                position,
                name,
            } => format!("{} {position} on {bus}, {name}", chain[*position].name()),
            Self::BusWindow { bus } => format!("HDR window on {bus}"),
            Self::SecondaryVolume { name } => format!("output {name} volume"),
            Self::EventParameter {
                event, parameter, ..
            } => format!("event {event} parameter {parameter} default"),
            Self::GlobalParameter { name } => format!("global {name} default"),
        }
    }
}

/// What a target holds. Numbers read as the file writes them, so a value and
/// the file's text compare exactly.
#[derive(Clone, Debug, PartialEq)]
pub enum RemoteValue {
    Number(f64),
    Window(Option<HdrConfig>),
}

impl RemoteValue {
    pub fn text(&self) -> String {
        match self {
            Self::Number(number) => number.to_string(),
            Self::Window(None) => "off".to_owned(),
            Self::Window(Some(window)) => format!(
                "threshold {} dB, ratio {}",
                window.threshold_db, window.ratio
            ),
        }
    }
}

/// A number as the file writes it: the shortest text that reads back the same.
pub(super) fn number(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(f64::from(value))
}

/// Where an edit goes, if anywhere.
#[derive(Clone, Debug, PartialEq)]
pub enum Mapped {
    Persistent {
        target: RemoteTarget,
        value: RemoteValue,
    },
    /// It acts on the game playing now, and this says why it stays there.
    Transient(String),
}

const VOICE: &str = "A voice lasts as long as it plays, so this stays on the game.";
const GRAPH: &str = "A graph belongs to the voice that plays it, so this stays on the game.";
const SWITCH: &str = "Mute, solo and pause are no part of the mixer's settings.";
const CHAIN: &str = "The rack authors a chain's shape and bypass, so this stays on the game.";
const EVENT: &str = "An event's playback is the game's, so this stays on the game.";
const OTHER: &str = "This has no home in the project, so it stays on the game.";

fn transient(reason: impl Into<String>) -> Mapped {
    Mapped::Transient(reason.into())
}

/// Where `edit`, made from the snapshot `mix`, can be saved. `event_asset` names
/// the asset an event instance was made from.
pub fn map_edit(
    edit: &AudioLiveEdit,
    mix: &AudioInspection,
    event_asset: &dyn Fn(&AudioEventInspection) -> Result<String, String>,
) -> Mapped {
    use AudioLiveEdit as Edit;
    match edit {
        Edit::BusVolume { bus, volume, .. } => bus_target(mix, *bus, |bus| {
            (
                RemoteTarget::BusVolume { bus },
                RemoteValue::Number(number(gain_db(*volume))),
            )
        }),
        Edit::VcaVolume { vca, volume, .. } => match mix.vcas.iter().find(|held| held.id == *vca) {
            Some(held) => Mapped::Persistent {
                target: RemoteTarget::VcaVolume {
                    vca: held.name.clone(),
                },
                value: RemoteValue::Number(number(gain_db(*volume))),
            },
            None => transient("The game has no such VCA."),
        },
        Edit::BusSend {
            source,
            target,
            level,
            tap,
        } => match (bus_name(mix, *source), bus_name(mix, *target)) {
            (Some(source), Some(target)) => Mapped::Persistent {
                target: RemoteTarget::Send {
                    source,
                    target,
                    tap: *tap,
                },
                value: RemoteValue::Number(number(*level)),
            },
            _ => transient("The game has no such bus."),
        },
        Edit::EffectParameter {
            effect,
            index,
            value,
        } => map_effect(mix, effect, *index, value),
        Edit::EventParameter { event, name, value } => {
            map_event(mix, *event, name, event_asset, |kind| match kind {
                ParameterKind::Continuous { .. } => Some(number(*value)),
                _ => Some(f64::from(value.round())),
            })
        }
        Edit::EventLabel { event, name, label } => {
            map_event(mix, *event, name, event_asset, |kind| match kind {
                ParameterKind::Labeled { labels, .. } => labels
                    .iter()
                    .position(|held| held == label)
                    .map(|index| index as f64),
                _ => None,
            })
        }
        Edit::GlobalParameter { name, value } => Mapped::Persistent {
            target: RemoteTarget::GlobalParameter { name: name.clone() },
            value: RemoteValue::Number(number(*value)),
        },
        Edit::Mix { edit } => lane(edit, |edit| map_mix(mix, edit)),
        Edit::Output { edit } => lane(edit, map_output),
        Edit::VoiceVolume { .. }
        | Edit::VoiceRate { .. }
        | Edit::VoicePan { .. }
        | Edit::VoicePause { .. }
        | Edit::VoiceStop { .. }
        | Edit::VoiceSeek { .. }
        | Edit::VoiceLoop { .. }
        | Edit::VoiceKeyOff { .. } => transient(VOICE),
        Edit::GraphDefinition { .. } | Edit::GraphValue { .. } | Edit::GraphTrigger { .. } => {
            transient(GRAPH)
        }
        Edit::BusMute { .. } | Edit::BusSolo { .. } | Edit::BusPause { .. } => transient(SWITCH),
        Edit::EffectBypass { .. }
        | Edit::EffectMove { .. }
        | Edit::EffectRemove { .. }
        | Edit::EffectAdd { .. } => transient(CHAIN),
        Edit::EventStart { .. }
        | Edit::EventStop { .. }
        | Edit::EventVolume { .. }
        | Edit::EventRate { .. }
        | Edit::EventPause { .. }
        | Edit::EventSeek { .. }
        | Edit::EventKeyOff { .. } => transient(EVENT),
        _ => transient(OTHER),
    }
}

fn bus_name(mix: &AudioInspection, bus: BusId) -> Option<String> {
    mix.buses
        .iter()
        .find(|held| held.id == bus)
        .map(|held| held.path.clone())
}

fn bus_target(
    mix: &AudioInspection,
    bus: BusId,
    make: impl FnOnce(String) -> (RemoteTarget, RemoteValue),
) -> Mapped {
    match bus_name(mix, bus) {
        Some(name) => {
            let (target, value) = make(name);
            Mapped::Persistent { target, value }
        }
        None => transient("The game has no such bus."),
    }
}

fn map_effect(
    mix: &AudioInspection,
    handle: &EffectHandle,
    index: usize,
    value: &DspValue<'static>,
) -> Mapped {
    let EffectTarget::Bus(id) = handle.target else {
        return transient(VOICE);
    };
    let Some(bus) = mix.buses.iter().find(|held| held.id == id) else {
        return transient("The game has no such bus.");
    };
    let Some(position) = bus.effects.iter().position(|held| held.handle == *handle) else {
        return transient("The game has no such effect.");
    };
    let effect = &bus.effects[position];
    let Some(parameter) = effect.parameters.get(index) else {
        return transient("This effect has no such parameter.");
    };
    let name = parameter.descriptor.name.to_string();
    if effect.kind == DspEffectKind::Custom
        || param_place(effect.kind, &name) == ParamPlace::NotStored
    {
        return transient("The file has no key for this control, so it stays on the game.");
    }
    let number = match value {
        DspValue::Float(value) => number(*value),
        DspValue::Integer(value) => f64::from(*value),
        DspValue::Boolean(value) => f64::from(u8::from(*value)),
        _ => return transient("No key in the file holds this kind of value."),
    };
    Mapped::Persistent {
        target: RemoteTarget::EffectParameter {
            bus: bus.path.clone(),
            chain: bus.effects.iter().map(|held| held.kind).collect(),
            position,
            name,
        },
        value: RemoteValue::Number(number),
    }
}

fn map_event(
    mix: &AudioInspection,
    event: AudioEventId,
    name: &str,
    event_asset: &dyn Fn(&AudioEventInspection) -> Result<String, String>,
    value: impl FnOnce(&ParameterKind) -> Option<f64>,
) -> Mapped {
    let instance = mix
        .events
        .as_ref()
        .and_then(|events| events.instances.iter().find(|held| held.id == event));
    let Some(instance) = instance else {
        return transient("The game has no such event.");
    };
    let parameter = instance
        .parameters
        .iter()
        .find(|held| held.definition.name == name);
    let Some(parameter) = parameter else {
        return transient("This event has no such parameter.");
    };
    let Some(value) = value(&parameter.definition.kind) else {
        return transient("The parameter's default cannot hold this.");
    };
    match event_asset(instance) {
        Ok(asset) => Mapped::Persistent {
            target: RemoteTarget::EventParameter {
                asset,
                event: instance.name.clone(),
                parameter: name.to_owned(),
            },
            value: RemoteValue::Number(value),
        },
        Err(reason) => Mapped::Transient(reason),
    }
}

/// A lane's edit in its wire form, the one route to a type the runtime keeps to
/// itself.
fn lane(edit: &impl serde::Serialize, map: impl FnOnce(&Value) -> Option<Mapped>) -> Mapped {
    serde_json::to_value(edit)
        .ok()
        .and_then(|edit| map(&edit))
        .unwrap_or_else(|| transient(OTHER))
}

fn map_mix(mix: &AudioInspection, edit: &Value) -> Option<Mapped> {
    if edit.get("operation")?.as_str()? != "bus_hdr" {
        return None;
    }
    let bus: BusId = serde_json::from_value(edit.get("bus")?.clone()).ok()?;
    let window: Option<HdrConfig> = serde_json::from_value(edit.get("config")?.clone()).ok()?;
    Some(bus_target(mix, bus, |bus| {
        (RemoteTarget::BusWindow { bus }, RemoteValue::Window(window))
    }))
}

fn map_output(edit: &Value) -> Option<Mapped> {
    if edit.get("operation")?.as_str()? != "secondary_volume" {
        return None;
    }
    let volume_db: f32 = serde_json::from_value(edit.get("volume_db")?.clone()).ok()?;
    Some(Mapped::Persistent {
        target: RemoteTarget::SecondaryVolume {
            name: edit.get("name")?.as_str()?.to_owned(),
        },
        value: RemoteValue::Number(number(volume_db)),
    })
}
