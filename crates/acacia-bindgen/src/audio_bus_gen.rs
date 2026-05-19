use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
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
    #[error("no project audio bus IDs are available in range 1..={PROJECT_AUDIO_BUS_ID_MAX}")]
    NoAvailableProjectBusIds,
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
    #[error("audio bus property '{property}' is generated more than once")]
    DuplicateProperty { property: String },
    #[error("'{value}' is not a valid C# identifier")]
    InvalidCsharpIdentifier { value: String },
    #[error("'{value}' is not a valid C# namespace")]
    InvalidCsharpNamespace { value: String },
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

pub fn next_available_project_bus_id(source: &str, path: String) -> Result<u32, AudioBusGenError> {
    let file: AudioBusFile =
        toml::from_str(source).map_err(|source| AudioBusGenError::Parse { path, source })?;
    if file.buses.is_empty() {
        return Err(AudioBusGenError::Empty);
    }
    validate_bus_graph(&file.buses, &file.retired_buses)?;

    let mut used = HashSet::new();
    for bus in &file.buses {
        if let Some(id) = bus.id {
            used.insert(id);
        }
    }
    for retired in &file.retired_buses {
        used.insert(retired.id);
    }

    (1..=PROJECT_AUDIO_BUS_ID_MAX)
        .find(|id| !used.contains(id))
        .ok_or(AudioBusGenError::NoAvailableProjectBusIds)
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
        {
            if !names.contains(replacement) {
                return Err(AudioBusGenError::MissingRetiredBusReplacement {
                    id: retired.id,
                    replacement: replacement.to_owned(),
                });
            }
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

pub fn emit_csharp_audio_buses(
    buses: &[AudioBusEntry],
    namespace: &str,
    class_name: &str,
) -> Result<String, AudioBusGenError> {
    validate_csharp_namespace(namespace)?;
    validate_csharp_identifier(class_name)?;

    if buses.is_empty() {
        return Err(AudioBusGenError::Empty);
    }

    let mut seen = HashSet::new();
    let mut properties = Vec::with_capacity(buses.len());
    for bus in buses {
        let property = to_csharp_bus_property(&bus.name)?;
        if !seen.insert(property.clone()) {
            return Err(AudioBusGenError::DuplicateProperty { property });
        }
        properties.push((bus, property));
    }

    let mut out = String::new();
    out.push_str("// Auto-generated by acacia-bindgen. Do not edit.\n\n");
    if namespace != "Acacia.Engine" {
        out.push_str("using Acacia.Engine;\n\n");
    }
    writeln!(out, "namespace {namespace};\n").unwrap();
    writeln!(out, "public static class {class_name}").unwrap();
    out.push_str("{\n");
    for (bus, property) in &properties {
        let escaped_name = escape_xml(&bus.name);
        writeln!(
            out,
            "    /// <summary>Generated ID for the {escaped_name} audio bus.</summary>"
        )
        .unwrap();
        writeln!(
            out,
            "    public static AudioBusId {property} => new({}u);",
            bus.id
        )
        .unwrap();
        writeln!(
            out,
            "    /// <summary>Typed handle for the {escaped_name} audio bus.</summary>"
        )
        .unwrap();
        writeln!(
            out,
            "    public static AudioBus {property}Bus => AudioMixer.GetBus({property});\n"
        )
        .unwrap();
    }
    out.push_str("}\n");
    Ok(out)
}

fn to_csharp_bus_property(name: &str) -> Result<String, AudioBusGenError> {
    let mut out = String::new();
    let mut word = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            word.push(ch);
        } else {
            push_pascal_word(&mut out, &mut word);
        }
    }
    push_pascal_word(&mut out, &mut word);

    if out.is_empty() {
        return Err(AudioBusGenError::EmptyName);
    }
    if out.as_bytes()[0].is_ascii_digit() {
        out.insert_str(0, "Bus");
    }
    Ok(out)
}

fn push_pascal_word(out: &mut String, word: &mut String) {
    if word.is_empty() {
        return;
    }
    let mut chars = word.chars();
    if let Some(first) = chars.next() {
        out.push(first.to_ascii_uppercase());
        for ch in chars {
            out.push(ch.to_ascii_lowercase());
        }
    }
    word.clear();
}

fn validate_csharp_namespace(namespace: &str) -> Result<(), AudioBusGenError> {
    if namespace
        .split('.')
        .all(|segment| is_valid_csharp_identifier(segment))
    {
        Ok(())
    } else {
        Err(AudioBusGenError::InvalidCsharpNamespace {
            value: namespace.to_owned(),
        })
    }
}

fn validate_csharp_identifier(value: &str) -> Result<(), AudioBusGenError> {
    if is_valid_csharp_identifier(value) {
        Ok(())
    } else {
        Err(AudioBusGenError::InvalidCsharpIdentifier {
            value: value.to_owned(),
        })
    }
}

fn is_valid_csharp_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first == '_' || first.is_ascii_alphabetic()) {
        return false;
    }
    chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
}

fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_project_settings_bus_graph() {
        let buses = parse_audio_bus_config(
            r#"
                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "SFX"
                id = 7
                parent = "Master"

                [[buses]]
                name = "UI"
                id = 42
                parent = "Master"
            "#,
            "test".to_owned(),
        )
        .unwrap();

        assert_eq!(
            buses,
            vec![
                AudioBusEntry {
                    name: "Master".to_owned(),
                    id: 0,
                },
                AudioBusEntry {
                    name: "SFX".to_owned(),
                    id: 7,
                },
                AudioBusEntry {
                    name: "UI".to_owned(),
                    id: 42,
                },
            ]
        );
    }

    #[test]
    fn emits_strongly_typed_csharp_bus_ids() {
        let buses = vec![
            AudioBusEntry {
                name: "Master".to_owned(),
                id: 0,
            },
            AudioBusEntry {
                name: "SFX".to_owned(),
                id: 1,
            },
            AudioBusEntry {
                name: "Ambient/Forest".to_owned(),
                id: 2,
            },
        ];

        let csharp = emit_csharp_audio_buses(&buses, "Acacia.Game", "GameAudioBuses").unwrap();

        assert!(csharp.contains("using Acacia.Engine;"));
        assert!(csharp.contains("public static class GameAudioBuses"));
        assert!(csharp.contains("public static AudioBusId Master => new(0u);"));
        assert!(csharp.contains("public static AudioBusId Sfx => new(1u);"));
        assert!(csharp.contains("public static AudioBusId AmbientForest => new(2u);"));
        assert!(csharp.contains(
            "public static AudioBus AmbientForestBus => AudioMixer.GetBus(AmbientForest);"
        ));
    }

    #[test]
    fn explicit_ids_are_stable_when_config_order_changes() {
        let first = parse_audio_bus_config(
            r#"
                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "Music"
                id = 10
                parent = "Master"

                [[buses]]
                name = "SFX"
                id = 20
                parent = "Master"
            "#,
            "test".to_owned(),
        )
        .unwrap();
        let second = parse_audio_bus_config(
            r#"
                [[buses]]
                name = "SFX"
                id = 20
                parent = "Master"

                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "Music"
                id = 10
                parent = "Master"
            "#,
            "test".to_owned(),
        )
        .unwrap();

        for name in ["Master", "Music", "SFX"] {
            let first_id = first.iter().find(|bus| bus.name == name).unwrap().id;
            let second_id = second.iter().find(|bus| bus.name == name).unwrap().id;
            assert_eq!(first_id, second_id, "{name} id changed");
        }
    }

    #[test]
    fn rejects_duplicate_generated_properties() {
        let buses = vec![
            AudioBusEntry {
                name: "SFX".to_owned(),
                id: 0,
            },
            AudioBusEntry {
                name: "sfx".to_owned(),
                id: 1,
            },
        ];

        let err = emit_csharp_audio_buses(&buses, "Acacia.Game", "GameAudioBuses").unwrap_err();
        assert!(matches!(
            err,
            AudioBusGenError::DuplicateProperty { property } if property == "Sfx"
        ));
    }

    #[test]
    fn rejects_missing_parent() {
        let err = parse_audio_bus_config(
            r#"
                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "SFX"
                id = 1
                parent = "Missing"
            "#,
            "test".to_owned(),
        )
        .unwrap_err();

        assert!(matches!(
            err,
            AudioBusGenError::MissingParent { name, parent }
                if name == "SFX" && parent == "Missing"
        ));
    }

    #[test]
    fn rejects_multiple_roots() {
        let err = parse_audio_bus_config(
            r#"
                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "Music"
                id = 1
            "#,
            "test".to_owned(),
        )
        .unwrap_err();

        assert!(matches!(
            err,
            AudioBusGenError::InvalidRootCount { count: 2 }
        ));
    }

    #[test]
    fn rejects_cycles() {
        let err = parse_audio_bus_config(
            r#"
                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "A"
                id = 1
                parent = "B"

                [[buses]]
                name = "B"
                id = 2
                parent = "A"
            "#,
            "test".to_owned(),
        )
        .unwrap_err();

        assert!(matches!(err, AudioBusGenError::Cycle { .. }));
    }

    #[test]
    fn rejects_missing_bus_id() {
        let err = parse_audio_bus_config(
            r#"
                [[buses]]
                name = "Master"
            "#,
            "test".to_owned(),
        )
        .unwrap_err();

        assert!(matches!(
            err,
            AudioBusGenError::MissingBusId { name } if name == "Master"
        ));
    }

    #[test]
    fn rejects_duplicate_bus_ids() {
        let err = parse_audio_bus_config(
            r#"
                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "Music"
                id = 1
                parent = "Master"

                [[buses]]
                name = "SFX"
                id = 1
                parent = "Master"
            "#,
            "test".to_owned(),
        )
        .unwrap_err();

        assert!(matches!(err, AudioBusGenError::DuplicateBusId { id: 1 }));
    }

    #[test]
    fn rejects_missing_master_bus() {
        let err = parse_audio_bus_config(
            r#"
                [[buses]]
                name = "Root"
                id = 1
            "#,
            "test".to_owned(),
        )
        .unwrap_err();

        assert!(matches!(err, AudioBusGenError::MissingMasterBus));
    }

    #[test]
    fn rejects_master_bus_with_nonzero_id() {
        let err = parse_audio_bus_config(
            r#"
                [[buses]]
                name = "Master"
                id = 1
            "#,
            "test".to_owned(),
        )
        .unwrap_err();

        assert!(matches!(
            err,
            AudioBusGenError::InvalidMasterBusId { id: 1 }
        ));
    }

    #[test]
    fn rejects_non_master_bus_with_reserved_zero_id() {
        let err = parse_audio_bus_config(
            r#"
                [[buses]]
                name = "Root"
                id = 0
            "#,
            "test".to_owned(),
        )
        .unwrap_err();

        assert!(matches!(
            err,
            AudioBusGenError::ReservedMasterBusId { name } if name == "Root"
        ));
    }

    #[test]
    fn rejects_master_bus_with_parent() {
        let err = parse_audio_bus_config(
            r#"
                [[buses]]
                name = "Root"
                id = 1

                [[buses]]
                name = "Master"
                id = 0
                parent = "Root"
            "#,
            "test".to_owned(),
        )
        .unwrap_err();

        assert!(matches!(err, AudioBusGenError::MasterBusMustBeRoot));
    }

    #[test]
    fn rejects_project_bus_id_outside_reserved_range() {
        let err = parse_audio_bus_config(
            r#"
                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "PackageReserved"
                id = 10000
                parent = "Master"
            "#,
            "test".to_owned(),
        )
        .unwrap_err();

        assert!(matches!(
            err,
            AudioBusGenError::BusIdOutOfProjectRange { name, id: 10000, max: PROJECT_AUDIO_BUS_ID_MAX }
                if name == "PackageReserved"
        ));
    }

    #[test]
    fn retired_bus_ids_are_excluded_from_allocation() {
        let next = next_available_project_bus_id(
            r#"
                [[retired_buses]]
                id = 2
                name = "OldSFX"
                replacement = "SFX"

                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "Music"
                id = 1
                parent = "Master"

                [[buses]]
                name = "SFX"
                id = 3
                parent = "Master"
            "#,
            "test".to_owned(),
        )
        .unwrap();

        assert_eq!(next, 4);
    }

    #[test]
    fn rejects_active_bus_using_retired_id() {
        let err = parse_audio_bus_config(
            r#"
                [[retired_buses]]
                id = 2
                name = "OldSFX"

                [[buses]]
                name = "Master"
                id = 0

                [[buses]]
                name = "SFX"
                id = 2
                parent = "Master"
            "#,
            "test".to_owned(),
        )
        .unwrap_err();

        assert!(matches!(
            err,
            AudioBusGenError::ActiveBusUsesRetiredId { name, id: 2 } if name == "SFX"
        ));
    }

    #[test]
    fn rejects_retired_bus_replacement_that_does_not_exist() {
        let err = parse_audio_bus_config(
            r#"
                [[retired_buses]]
                id = 2
                replacement = "Missing"

                [[buses]]
                name = "Master"
                id = 0
            "#,
            "test".to_owned(),
        )
        .unwrap_err();

        assert!(matches!(
            err,
            AudioBusGenError::MissingRetiredBusReplacement { id: 2, replacement } if replacement == "Missing"
        ));
    }

    #[test]
    fn rejects_retiring_master_bus_id() {
        let err = parse_audio_bus_config(
            r#"
                [[retired_buses]]
                id = 0

                [[buses]]
                name = "Master"
                id = 0
            "#,
            "test".to_owned(),
        )
        .unwrap_err();

        assert!(matches!(err, AudioBusGenError::RetiredMasterBusId));
    }
}
