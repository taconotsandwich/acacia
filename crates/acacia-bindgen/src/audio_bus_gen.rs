use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::Deserialize;

pub const PROJECT_AUDIO_BUS_ID_MAX: u32 = 9_999;
const MASTER_AUDIO_BUS_NAME: &str = "Master";
const MASTER_AUDIO_BUS_ID: u32 = 0;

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
    #[error("audio bus config does not declare any buses")]
    Empty,
    #[error("audio bus name cannot be empty")]
    EmptyName,
    #[error("audio bus '{name}' must declare an explicit id")]
    MissingBusId { name: String },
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
    #[error("audio bus config must declare a Master bus with id 0")]
    MissingMasterBus,
    #[error("audio bus Master must use id 0, found {id}")]
    InvalidMasterBusId { id: u32 },
    #[error("audio bus Master must be the root bus")]
    MasterBusMustBeRoot,
    #[error("audio bus '{name}' is declared more than once")]
    DuplicateBusName { name: String },
    #[error("audio bus config must declare exactly one root bus, found {count}")]
    InvalidRootCount { count: usize },
    #[error("audio bus '{name}' references missing parent '{parent}'")]
    MissingParent { name: String, parent: String },
    #[error("audio bus '{name}' cannot use itself as parent")]
    SelfParent { name: String },
    #[error("audio bus graph contains a cycle involving '{name}'")]
    Cycle { name: String },
}

#[derive(Debug, Default, Deserialize)]
struct AudioBusFile {
    #[serde(default)]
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
    if file.buses.is_empty() {
        return Err(AudioBusGenError::Empty);
    }

    validate_bus_graph(&file.buses, &file.retired_buses)?;

    file.buses
        .into_iter()
        .map(|bus| {
            let name = bus.name.trim().to_owned();
            let id = bus
                .id
                .ok_or_else(|| AudioBusGenError::MissingBusId { name: name.clone() })?;
            Ok(AudioBusEntry { name, id })
        })
        .collect()
}

fn validate_bus_graph(
    buses: &[NamedBus],
    retired_buses: &[RetiredBus],
) -> Result<(), AudioBusGenError> {
    let mut names = HashSet::new();
    let mut ids = HashSet::new();
    let mut ids_by_name = HashMap::new();
    let mut retired_ids = HashSet::new();
    let mut parents = HashMap::new();
    let mut root_count = 0usize;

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
        if !names.insert(name.to_owned()) {
            return Err(AudioBusGenError::DuplicateBusName {
                name: name.to_owned(),
            });
        }
        let id = bus.id.ok_or_else(|| AudioBusGenError::MissingBusId {
            name: name.to_owned(),
        })?;
        if id > PROJECT_AUDIO_BUS_ID_MAX {
            return Err(AudioBusGenError::BusIdOutOfProjectRange {
                name: name.to_owned(),
                id,
                max: PROJECT_AUDIO_BUS_ID_MAX,
            });
        }
        if id == MASTER_AUDIO_BUS_ID && name != MASTER_AUDIO_BUS_NAME {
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
        ids_by_name.insert(name.to_owned(), id);

        let parent = bus
            .parent
            .as_deref()
            .map(str::trim)
            .filter(|parent| !parent.is_empty())
            .map(str::to_owned);
        if parent.is_none() {
            root_count += 1;
        }
        parents.insert(name.to_owned(), parent);
    }

    if root_count != 1 {
        return Err(AudioBusGenError::InvalidRootCount { count: root_count });
    }

    let Some(master_id) = ids_by_name.get(MASTER_AUDIO_BUS_NAME).copied() else {
        return Err(AudioBusGenError::MissingMasterBus);
    };
    if master_id != MASTER_AUDIO_BUS_ID {
        return Err(AudioBusGenError::InvalidMasterBusId { id: master_id });
    }
    if parents
        .get(MASTER_AUDIO_BUS_NAME)
        .and_then(|parent| parent.as_ref())
        .is_some()
    {
        return Err(AudioBusGenError::MasterBusMustBeRoot);
    }

    for retired in retired_buses {
        if let Some(replacement) = retired
            .replacement
            .as_deref()
            .map(str::trim)
            .filter(|replacement| !replacement.is_empty())
            && !names.contains(replacement)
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
