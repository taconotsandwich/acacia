//! What a document must satisfy to save. Each module registers checks for the
//! data types it knows with [`document_check!`]; a session runs every check of
//! its data type on the text it is about to write.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fmt;

use acacia_app::SettingsProvider;
use acacia_audio::{AudioConfig, AudioError};
use acacia_bindgen::audio_bus_gen::{AudioBusEntry, load_audio_bus_config};
use acacia_editor_rs::EditorContext;
use serde::de::DeserializeOwned;

use super::host;

/// The settings file that declares the project's buses.
pub const MIXER_SETTINGS_PATH: &str = "settings/project/audio_mixer.acaciadata";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    /// The document does not save while this stands.
    Error,
    /// The document saves, and the author should look at this.
    Warning,
}

/// One finding about a document, or about the attempt to save it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    /// The field it is about, in the document's field path syntax.
    pub field: Option<String>,
    pub message: String,
}

impl Diagnostic {
    pub fn error(field: Option<&str>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Error,
            field: field.map(ToString::to_string),
            message: message.into(),
        }
    }

    pub fn warning(field: Option<&str>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Warning,
            field: field.map(ToString::to_string),
            message: message.into(),
        }
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let severity = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        match &self.field {
            Some(field) => write!(formatter, "{severity}: {field}: {}", self.message),
            None => write!(formatter, "{severity}: {}", self.message),
        }
    }
}

/// One registered check of the documents of `data_type`.
pub struct DocumentCheck {
    pub data_type: &'static str,
    pub check: fn(&str) -> Vec<Diagnostic>,
}

/// Register `check` for the documents of `data_type`. Any number of modules
/// may register checks of one data type; a document must pass them all.
#[macro_export]
macro_rules! document_check {
    ($data_type:expr, $check:path) => {
        const DOCUMENT_CHECK: $crate::document::DocumentCheck = $crate::document::DocumentCheck {
            data_type: $data_type,
            check: $check,
        };

        pub(crate) fn register_document_check(registry: &mut acacia_editor_protocol::EditorRegistry) {
            registry.add(DOCUMENT_CHECK);
        }
    };
}

thread_local! {
    static CHECKED_PATH: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The project path of the document whose checks are running, for a check that
/// must know where a document stands among the documents it refers to.
pub fn checked_path() -> String {
    CHECKED_PATH.with_borrow(Clone::clone)
}

/// Every finding of the checks of `data_type` on `text`, the document at `path`.
pub(super) fn diagnose(data_type: &str, path: &str, text: &str) -> Vec<Diagnostic> {
    CHECKED_PATH.with_borrow_mut(|checked| path.clone_into(checked));
    acacia_editor_protocol::editor_registry()
        .entries::<DocumentCheck>()
        .iter()
        .filter(|check| check.data_type == data_type)
        .flat_map(|check| (check.check)(text))
        .collect()
}

/// Decode `text` as a `D`, as the importer will.
pub fn parse_document<D: DeserializeOwned>(text: &str) -> Result<D, Diagnostic> {
    toml::from_str(text).map_err(|error| Diagnostic::error(None, error.to_string()))
}

/// Decode `text` as a `D` and hold it to `validate`, as the importer will.
pub fn parse_valid<D: DeserializeOwned>(
    text: &str,
    validate: impl FnOnce(&D) -> Result<(), AudioError>,
) -> Result<D, Diagnostic> {
    let document = parse_document(text)?;
    validate(&document).map_err(|error| Diagnostic::error(None, error.to_string()))?;
    Ok(document)
}

/// An error for each reference the project cannot resolve. Each reference is
/// an asset id or an asset key, the forms the importer resolves; a package or
/// builtin key is left for the import to judge.
pub fn asset_reference_diagnostics<'a>(references: impl IntoIterator<Item = &'a str>) -> Vec<Diagnostic> {
    let mut seen = HashSet::new();
    references
        .into_iter()
        .filter(|reference| seen.insert(*reference))
        .filter_map(|reference| match reference_exists(reference) {
            Ok(true) => None,
            Ok(false) => Some(Diagnostic::error(
                None,
                format!("Reference '{reference}' names no asset in this project."),
            )),
            Err(message) => Some(Diagnostic::error(
                None,
                format!("Reference '{reference}' could not be checked: {message}"),
            )),
        })
        .collect()
}

fn reference_exists(reference: &str) -> Result<bool, super::DocumentError> {
    if reference.starts_with("pkg://") || reference.starts_with("builtin://") {
        return Ok(true);
    }
    match reference.strip_prefix("project://") {
        Some(key) => {
            let path = key.split('#').next().unwrap_or(key);
            Ok(host::asset_at_path(path)?.is_some())
        }
        None => Ok(host::asset(reference)?.is_some()),
    }
}

/// A warning for each bus name the project's mixer does not declare. It is a
/// warning because the event still imports, and only fails to route at play.
pub fn bus_reference_diagnostics<'a>(field: &str, buses: impl IntoIterator<Item = &'a str>) -> Vec<Diagnostic> {
    let Ok(known) = project_bus_names() else {
        return Vec::new();
    };
    buses
        .into_iter()
        .filter(|bus| *bus != "Master" && !known.iter().any(|known| known == bus))
        .map(|bus| {
            Diagnostic::warning(
                Some(field),
                format!("Bus '{bus}' is not declared in {MIXER_SETTINGS_PATH}."),
            )
        })
        .collect()
}

/// The project's buses as the runtime numbers them. A project with no mixer
/// settings has only Master.
pub fn project_buses() -> Result<Vec<AudioBusEntry>, super::DocumentError> {
    let context = EditorContext::current().map_err(super::DocumentError::EditorContext)?;
    let root = context.project_root().ok_or(super::DocumentError::NoProjectOpen)?;
    let path = root.join(MIXER_SETTINGS_PATH);
    if !path.exists() {
        return Ok(Vec::new());
    }
    Ok(load_audio_bus_config(&path)?)
}

/// The buses the project's mixer settings declare, Master aside.
pub fn project_bus_names() -> Result<Vec<String>, super::DocumentError> {
    let context = EditorContext::current().map_err(super::DocumentError::EditorContext)?;
    let root = context.project_root().ok_or(super::DocumentError::NoProjectOpen)?;
    let config = match std::fs::read(root.join(MIXER_SETTINGS_PATH)) {
        Ok(bytes) => {
            let table = acacia_app::decode_authored_settings_table(&bytes)
                .map_err(|error| super::DocumentError::SettingsTable(error.to_string()))?;
            AudioConfig::from_settings_table(&table)?
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => AudioConfig::default(),
        Err(source) => {
            return Err(super::DocumentError::Io {
                path: MIXER_SETTINGS_PATH.into(),
                source,
            });
        }
    };
    Ok(config.buses.into_iter().map(|bus| bus.name).collect())
}

#[cfg(test)]
#[path = "../tests/document/check.rs"]
mod tests;
