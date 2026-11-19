use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::Deserialize;

pub const PROJECT_AUDIO_BUS_ID_MAX: u32 = 9_999;
const MASTER_AUDIO_BUS_NAME: &str = "Master";
const MASTER_AUDIO_BUS_ID: u32 = 0;
/// The buses of a settings file with no `buses` key, as `AudioConfig::default`
/// declares them.
const DEFAULT_AUDIO_BUS_NAMES: [&str; 4] = ["Music", "SFX", "Voice", "UI"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioBusEntry {
    pub name: String,
    pub id: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum AudioBusGenError {
    #[error("failed to read audio bus config '{path}': {source}")]
    Read {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse audio bus config '{path}': {source}")]
    Parse {
        path: String,
        #[source]
        source: toml::de::Error,
    },
    #[error("audio bus name cannot be empty")]
    EmptyName,
    #[error("audio bus id {id} is declared more than once")]
    DuplicateBusId { id: u32 },
    #[error("audio bus id 0 is reserved for the Master bus, but was used by '{name}'")]
    ReservedMasterBusId { name: String },
    #[error("audio bus '{name}' id {id} is outside the project range 0..={max}")]
    BusIdOutOfProjectRange { name: String, id: u32, max: u32 },
    #[error("active audio bus '{name}' uses retired id {id}")]
    ActiveBusUsesRetiredId { name: String, id: u32 },
    #[error("retired audio bus id {id} is declared more than once")]
    DuplicateRetiredBusId { id: u32 },
    #[error("Master bus id 0 cannot be retired")]
    RetiredMasterBusId,
    #[error("retired audio bus id {id} is outside the project range 1..={max}")]
    RetiredBusIdOutOfProjectRange { id: u32, max: u32 },
    #[error("retired audio bus id {id} references missing replacement '{replacement}'")]
    MissingRetiredBusReplacement { id: u32, replacement: String },
    #[error("no project audio bus IDs are available in range 1..={PROJECT_AUDIO_BUS_ID_MAX}")]
    NoAvailableProjectBusIds,
    #[error("audio bus name 'Master' is reserved for the root mixer bus")]
    ReservedMasterBusName,
    #[error("audio bus '{name}' is declared more than once")]
    DuplicateBusName { name: String },
    #[error("audio bus '{name}' references missing parent '{parent}'")]
    MissingParent { name: String, parent: String },
    #[error("audio bus '{name}' cannot use itself as parent")]
    SelfParent { name: String },
    #[error("audio bus graph contains a cycle involving '{name}'")]
    Cycle { name: String },
}

/// The part of the typed mixer settings that decides bus identity. Every other
/// key belongs to the runtime mixer.
#[derive(Debug, Deserialize)]
struct AudioBusFile {
    #[serde(default = "default_buses")]
    buses: Vec<NamedBus>,
    #[serde(default)]
    retired_buses: Vec<RetiredBus>,
}

#[derive(Debug, Deserialize)]
struct NamedBus {
    name: String,
    id: Option<u32>,
    #[serde(default)]
    parent: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RetiredBus {
    id: u32,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    replacement: Option<String>,
}

fn default_buses() -> Vec<NamedBus> {
    DEFAULT_AUDIO_BUS_NAMES
        .into_iter()
        .map(|name| NamedBus {
            name: name.to_owned(),
            id: None,
            parent: None,
        })
        .collect()
}

pub fn load_audio_bus_config(path: &Path) -> Result<Vec<AudioBusEntry>, AudioBusGenError> {
    let source = std::fs::read_to_string(path).map_err(|source| AudioBusGenError::Read {
        path: path.display().to_string(),
        source,
    })?;
    parse_audio_bus_config(&source, path.display().to_string())
}

fn parse_audio_bus_config(
    source: &str,
    path: String,
) -> Result<Vec<AudioBusEntry>, AudioBusGenError> {
    let file: AudioBusFile =
        toml::from_str(source).map_err(|source| AudioBusGenError::Parse { path, source })?;
    validate_bus_graph(&file.buses, &file.retired_buses)?;
    resolve_bus_ids(&file.buses, &file.retired_buses)
}

pub fn next_available_project_bus_id(source: &str, path: String) -> Result<u32, AudioBusGenError> {
    let file: AudioBusFile =
        toml::from_str(source).map_err(|source| AudioBusGenError::Parse { path, source })?;
    validate_bus_graph(&file.buses, &file.retired_buses)?;

    let used: HashSet<u32> = resolve_bus_ids(&file.buses, &file.retired_buses)?
        .into_iter()
        .map(|bus| bus.id)
        .chain(file.retired_buses.iter().map(|retired| retired.id))
        .collect();

    (1..=PROJECT_AUDIO_BUS_ID_MAX)
        .find(|id| !used.contains(id))
        .ok_or(AudioBusGenError::NoAvailableProjectBusIds)
}

/// The ids the runtime mixer gives these buses: Master is the implicit root, and
/// a bus without an `id` takes the next one in document order that no bus claims
/// and no retired bus held. `mixer/topology/config.rs` in acacia-audio and
/// `AudioBusesGenerator.cs` apply the same rule.
fn resolve_bus_ids(
    buses: &[NamedBus],
    retired_buses: &[RetiredBus],
) -> Result<Vec<AudioBusEntry>, AudioBusGenError> {
    let claimed: HashSet<u32> = buses
        .iter()
        .filter_map(|bus| bus.id)
        .chain(retired_buses.iter().map(|retired| retired.id))
        .collect();
    let mut next_id = 1;
    let mut entries = Vec::with_capacity(buses.len() + 1);
    entries.push(AudioBusEntry {
        name: MASTER_AUDIO_BUS_NAME.to_owned(),
        id: MASTER_AUDIO_BUS_ID,
    });
    for bus in buses {
        let name = bus.name.trim().to_owned();
        let id = bus.id.unwrap_or_else(|| {
            while claimed.contains(&next_id) {
                next_id += 1;
            }
            next_id += 1;
            next_id - 1
        });
        if id > PROJECT_AUDIO_BUS_ID_MAX {
            return Err(AudioBusGenError::BusIdOutOfProjectRange {
                name,
                id,
                max: PROJECT_AUDIO_BUS_ID_MAX,
            });
        }
        entries.push(AudioBusEntry { name, id });
    }
    Ok(entries)
}

fn validate_bus_graph(
    buses: &[NamedBus],
    retired_buses: &[RetiredBus],
) -> Result<(), AudioBusGenError> {
    let mut ids = HashSet::new();
    let mut retired_ids = HashSet::new();
    let mut parents = HashMap::from([(MASTER_AUDIO_BUS_NAME.to_owned(), None)]);

    for retired in retired_buses {
        let _retired_name = retired.name.as_deref().map(str::trim);
        if retired.id == MASTER_AUDIO_BUS_ID {
            return Err(AudioBusGenError::RetiredMasterBusId);
        }
        if retired.id > PROJECT_AUDIO_BUS_ID_MAX {
            return Err(AudioBusGenError::RetiredBusIdOutOfProjectRange {
                id: retired.id,
                max: PROJECT_AUDIO_BUS_ID_MAX,
            });
        }
        if !retired_ids.insert(retired.id) {
            return Err(AudioBusGenError::DuplicateRetiredBusId { id: retired.id });
        }
    }

    for bus in buses {
        let name = bus.name.trim();
        if name.is_empty() {
            return Err(AudioBusGenError::EmptyName);
        }
        if name == MASTER_AUDIO_BUS_NAME {
            return Err(AudioBusGenError::ReservedMasterBusName);
        }
        if parents.contains_key(name) {
            return Err(AudioBusGenError::DuplicateBusName {
                name: name.to_owned(),
            });
        }
        if let Some(id) = bus.id {
            if id == MASTER_AUDIO_BUS_ID {
                return Err(AudioBusGenError::ReservedMasterBusId {
                    name: name.to_owned(),
                });
            }
            if !ids.insert(id) {
                return Err(AudioBusGenError::DuplicateBusId { id });
            }
            if retired_ids.contains(&id) {
                return Err(AudioBusGenError::ActiveBusUsesRetiredId {
                    name: name.to_owned(),
                    id,
                });
            }
        }

        // The runtime's routing rule: the declared parent, else the path
        // prefix of the name, else Master.
        let parent = bus
            .parent
            .as_deref()
            .map(str::trim)
            .or_else(|| name.rsplit_once('/').map(|(parent, _)| parent))
            .unwrap_or(MASTER_AUDIO_BUS_NAME);
        parents.insert(name.to_owned(), Some(parent.to_owned()));
    }

    for retired in retired_buses {
        if let Some(replacement) = retired
            .replacement
            .as_deref()
            .map(str::trim)
            .filter(|replacement| !replacement.is_empty())
            && !parents.contains_key(replacement)
        {
            return Err(AudioBusGenError::MissingRetiredBusReplacement {
                id: retired.id,
                replacement: replacement.to_owned(),
            });
        }
    }

    for (name, parent) in &parents {
        let Some(parent) = parent else {
            continue;
        };
        if parent == name {
            return Err(AudioBusGenError::SelfParent { name: name.clone() });
        }
        if !parents.contains_key(parent) {
            return Err(AudioBusGenError::MissingParent {
                name: name.clone(),
                parent: parent.clone(),
            });
        }
    }

    for name in parents.keys() {
        let mut seen = HashSet::new();
        let mut current = name.as_str();
        while let Some(Some(parent)) = parents.get(current) {
            if !seen.insert(current.to_owned()) {
                return Err(AudioBusGenError::Cycle {
                    name: current.to_owned(),
                });
            }
            current = parent;
        }
    }

    Ok(())
}

#[cfg(test)]
#[path = "tests/audio_bus_gen/mod.rs"]
mod tests;
