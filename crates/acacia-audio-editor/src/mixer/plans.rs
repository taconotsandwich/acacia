//! Mixer commands as field edits. A command is planned against the settings
//! text and checked as a whole before the first edit reaches the file, because
//! the settings journal does not validate the mixer's rules itself.

use acacia_app::{AuthoringSettingsProvider, SettingsProvider};
use acacia_audio::AudioConfig;
use acacia_audio::config::{BusConfig, RetiredBusConfig};
use acacia_bindgen::audio_bus_gen::{AudioBusEntry, next_available_project_bus_id};

use super::bus_bindings::{names_in_bindings, rename_in_bindings};
use crate::document::{FieldEdit, MIXER_SETTINGS_PATH};

/// The root bus every mixer has, which no file declares.
pub use acacia_audio::event::MASTER_BUS;

/// The mixer `text` declares. A missing file reads as an empty text, and means
/// the engine's default mixer.
pub fn load_mixer(text: &str) -> Result<AudioConfig, String> {
    let table = acacia_app::decode_authored_settings_table(text.as_bytes())?;
    AudioConfig::from_settings_table(&table).map_err(|error| error.to_string())
}

/// A file with no `buses` key means the default buses, and an array can only
/// be appended to as `[[buses]]` tables once the file holds some.
pub(super) fn declared_mixer(text: &str) -> Result<AudioConfig, String> {
    let table = acacia_app::decode_authored_settings_table(text.as_bytes())?;
    if !table.contains_key("buses") {
        return Err(format!(
            "{MIXER_SETTINGS_PATH} declares no [[buses]]. Declare one there to edit the mixer."
        ));
    }
    load_mixer(text)
}

pub(super) fn checked(config: &AudioConfig) -> Result<(), String> {
    config
        .to_value_table()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub(super) fn bus_index(config: &AudioConfig, bus: &str) -> Result<usize, String> {
    config
        .buses
        .iter()
        .position(|declared| declared.name == bus)
        .ok_or_else(|| format!("The mixer declares no bus '{bus}'."))
}

/// Append the bus `name` under Master, with an id no bus has held.
pub fn plan_add_bus(text: &str, name: &str) -> Result<Vec<FieldEdit>, String> {
    let mut config = declared_mixer(text)?;
    let id = next_available_project_bus_id(text, MIXER_SETTINGS_PATH.to_string())
        .map_err(|error| error.to_string())?;
    let index = config.buses.len();
    config.buses.push(acacia_audio::config::BusConfig {
        name: name.to_string(),
        id: Some(id),
        ..Default::default()
    });
    checked(&config)?;
    Ok(vec![
        FieldEdit::Add {
            path: "buses".into(),
        },
        FieldEdit::set(format!("buses[{index}].name"), name),
        FieldEdit::set(format!("buses[{index}].id"), id.to_string()),
        FieldEdit::set(format!("buses[{index}].parent"), MASTER_BUS),
    ])
}

/// Set the fader of `bus`, which may be Master.
pub fn plan_set_volume(text: &str, bus: &str, volume_db: f32) -> Result<Vec<FieldEdit>, String> {
    let mut config = load_mixer(text)?;
    if bus == MASTER_BUS {
        let table = acacia_app::decode_authored_settings_table(text.as_bytes())?;
        if !table.contains_key("master") {
            return Err(format!(
                "{MIXER_SETTINGS_PATH} declares no [master] table. Declare one there to set its volume."
            ));
        }
        config.master.volume_db = volume_db;
        checked(&config)?;
        return Ok(vec![FieldEdit::set(
            "master.volume_db",
            volume_db.to_string(),
        )]);
    }
    let mut config = declared_mixer(text).map(|_| config)?;
    let index = bus_index(&config, bus)?;
    config.buses[index].volume_db = volume_db;
    checked(&config)?;
    Ok(vec![FieldEdit::set(
        format!("buses[{index}].volume_db"),
        volume_db.to_string(),
    )])
}

/// Set the volume of `vca`.
pub fn plan_set_vca_volume(
    text: &str,
    vca: &str,
    volume_db: f32,
) -> Result<Vec<FieldEdit>, String> {
    let mut config = load_mixer(text)?;
    let index = config
        .vcas
        .iter()
        .position(|candidate| candidate.name == vca)
        .ok_or_else(|| format!("The mixer declares no VCA '{vca}'."))?;
    config.vcas[index].volume_db = volume_db;
    checked(&config)?;
    Ok(vec![FieldEdit::set(
        format!("vcas[{index}].volume_db"),
        volume_db.to_string(),
    )])
}

/// Rename `bus`, and every field of the mixer that names it. Its id stays, so
/// what the game holds keeps routing to it. Documents that name the bus are
/// not settings: the caller changes them with this, under one undo group.
pub fn plan_rename_bus(text: &str, bus: &str, name: &str) -> Result<Vec<FieldEdit>, String> {
    let mut config = declared_mixer(text)?;
    let index = bus_index(&config, bus)?;
    let mut edits = vec![FieldEdit::set(format!("buses[{index}].name"), name)];
    config.buses[index].name = name.to_string();
    for (index, declared) in config.buses.iter_mut().enumerate() {
        if declared.parent.as_deref() == Some(bus) {
            declared.parent = Some(name.to_string());
            edits.push(FieldEdit::set(format!("buses[{index}].parent"), name));
        }
        if let Some(sidechain) = declared.sidechain.as_mut().filter(|s| s.key_bus == bus) {
            sidechain.key_bus = name.to_string();
            edits.push(FieldEdit::set(
                format!("buses[{index}].sidechain.key_bus"),
                name,
            ));
        }
    }
    for (index, send) in config.sends.iter_mut().enumerate() {
        if send.source == bus {
            send.source = name.to_string();
            edits.push(FieldEdit::set(format!("sends[{index}].source"), name));
        }
        if send.target == bus {
            send.target = name.to_string();
            edits.push(FieldEdit::set(format!("sends[{index}].target"), name));
        }
    }
    for (index, retired) in config.retired_buses.iter_mut().enumerate() {
        if retired.replacement.as_deref() == Some(bus) {
            retired.replacement = Some(name.to_string());
            edits.push(FieldEdit::set(
                format!("retired_buses[{index}].replacement"),
                name,
            ));
        }
    }
    edits.extend(rename_in_bindings(&mut config, bus, name));
    checked(&config)?;
    Ok(edits)
}

/// What in the mixer still names `bus`, each as a phrase.
pub(super) fn named_by(config: &AudioConfig, bus: &str) -> Vec<String> {
    let mut names = Vec::new();
    for declared in &config.buses {
        if declared.parent.as_deref() == Some(bus) {
            names.push(format!("the parent of '{}'", declared.name));
        }
        if declared
            .sidechain
            .as_ref()
            .is_some_and(|sidechain| sidechain.key_bus == bus)
        {
            names.push(format!("the sidechain of '{}'", declared.name));
        }
    }
    for send in &config.sends {
        if send.source == bus || send.target == bus {
            names.push(format!(
                "a send from '{}' to '{}'",
                send.source, send.target
            ));
        }
    }
    for retired in &config.retired_buses {
        if retired.replacement.as_deref() == Some(bus) {
            names.push(format!("a retired bus, id {}", retired.id));
        }
    }
    names.extend(names_in_bindings(config, bus));
    names
}

/// The bus `bus` feeds, by its `parent` or by the path in its name.
pub(super) fn parent_of(bus: &BusConfig) -> &str {
    bus.parent
        .as_deref()
        .or_else(|| bus.name.rsplit_once('/').map(|(parent, _)| parent))
        .unwrap_or(MASTER_BUS)
}

/// The id removing `declared` retires, and the bus its sound then goes to.
/// `resolved` holds the ids the file gives its buses.
pub(super) fn removal_of(
    declared: &BusConfig,
    resolved: &[AudioBusEntry],
) -> Result<(u32, String), String> {
    let id = resolved
        .iter()
        .find(|entry| entry.name == declared.name)
        .map(|entry| entry.id)
        .ok_or_else(|| format!("Bus '{}' resolves to no id.", declared.name))?;
    Ok((id, parent_of(declared).to_string()))
}

/// Remove `bus`, which nothing else in the mixer may name, and retire its id:
/// `resolved` holds the ids the file gives its buses. Sound routed to the id
/// goes where the bus fed. The last bus leaves an empty list behind, because a
/// file with no list means the default buses.
pub fn plan_remove_bus(
    text: &str,
    resolved: &[AudioBusEntry],
    bus: &str,
) -> Result<Vec<FieldEdit>, String> {
    let mut config = declared_mixer(text)?;
    let index = bus_index(&config, bus)?;
    if let Some(by) = named_by(&config, bus).first() {
        return Err(format!("Bus '{bus}' is still named by {by}."));
    }
    let (id, replacement) = removal_of(&config.buses[index], resolved)?;
    config.buses.remove(index);
    let retired = config.retired_buses.len();
    config.retired_buses.push(RetiredBusConfig {
        id,
        name: Some(bus.to_string()),
        replacement: Some(replacement.clone()),
    });
    checked(&config)?;
    let mut edits = vec![FieldEdit::Remove {
        path: "buses".into(),
        index,
    }];
    if config.buses.is_empty() {
        edits.push(FieldEdit::set("buses", "[]"));
    }
    edits.extend([
        FieldEdit::Add {
            path: "retired_buses".into(),
        },
        FieldEdit::set(format!("retired_buses[{retired}].id"), id.to_string()),
        FieldEdit::set(format!("retired_buses[{retired}].name"), bus),
        FieldEdit::set(format!("retired_buses[{retired}].replacement"), replacement),
    ]);
    Ok(edits)
}
