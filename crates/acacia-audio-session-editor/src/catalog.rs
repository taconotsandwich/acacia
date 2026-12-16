//! The events, state groups and mixer of the whole project, read as they are saved.

use std::fmt;

use acacia_app::{SettingsDecodeError, SettingsError, SettingsProvider};
use acacia_audio::{AudioEvent, AudioMixerSettings, AudioStateGroup};
use acacia_editor_rs::{EditorContext, EditorContextError};

use crate::document::{DocumentError, DocumentSession, MIXER_SETTINGS_PATH, host};

/// Failure when reading audio documents or mixer settings from the open project.
#[derive(Debug)]
pub enum CatalogError {
    EditorContext(EditorContextError),
    NoProjectOpen,
    Document(DocumentError),
    Io { path: String, source: std::io::Error },
    SettingsTable(SettingsDecodeError),
    Settings(SettingsError),
}

impl From<EditorContextError> for CatalogError {
    fn from(error: EditorContextError) -> Self {
        Self::EditorContext(error)
    }
}

impl From<DocumentError> for CatalogError {
    fn from(error: DocumentError) -> Self {
        Self::Document(error)
    }
}

impl From<SettingsDecodeError> for CatalogError {
    fn from(error: SettingsDecodeError) -> Self {
        Self::SettingsTable(error)
    }
}

impl From<SettingsError> for CatalogError {
    fn from(error: SettingsError) -> Self {
        Self::Settings(error)
    }
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EditorContext(error) => write!(f, "{error}"),
            Self::SettingsTable(error) => write!(f, "{error}"),
            Self::NoProjectOpen => write!(f, "No project is open"),
            Self::Document(error) => write!(f, "{error}"),
            Self::Io { source, .. } => write!(f, "{source}"),
            Self::Settings(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for CatalogError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EditorContext(error) => Some(error),
            Self::Document(error) => Some(error),
            Self::Io { source, .. } => Some(source),
            Self::SettingsTable(error) => Some(error),
            Self::Settings(error) => Some(error),
            _ => None,
        }
    }
}

pub const EVENT_DATA_TYPE: &str = "acacia.audio.audioevent";
pub const SNAPSHOT_DATA_TYPE: &str = "acacia.audio.audiosnapshot";
pub const STATE_GROUP_DATA_TYPE: &str = "acacia.audio.audiostategroup";
pub const MIXER_DATA_TYPE: &str = "AudioMixerSettingsAsset";
/// The settings category of the project's mixer.
pub const MIXER_CATEGORY: &str = "audio_mixer";

/// The mixer `text` declares. A missing file reads as an empty text, and means
/// the engine's default mixer.
pub fn load_mixer(text: &str) -> Result<AudioMixerSettings, CatalogError> {
    let table = acacia_app::decode_authored_settings_table(text.as_bytes())?;
    Ok(AudioMixerSettings::from_settings_table(&table)?)
}

/// Events, each with the path of its document.
pub type PathedEvents = Vec<(String, AudioEvent)>;

#[derive(Default)]
pub struct ProjectDocuments {
    /// Each event with its path.
    pub events: PathedEvents,
    /// Each state group with its path.
    pub state_groups: Vec<(String, AudioStateGroup)>,
    /// The mixer settings, or their defaults while there is no file.
    pub mixer: AudioMixerSettings,
    /// What could not be read, as a line naming the document and why.
    pub unreadable: Vec<String>,
}

pub fn project_documents() -> Result<ProjectDocuments, CatalogError> {
    let mut documents = ProjectDocuments::default();
    match project_mixer() {
        Ok(mixer) => documents.mixer = mixer,
        Err(reason) => documents.unreadable.push(format!("{MIXER_SETTINGS_PATH}: {reason}")),
    }
    for asset in host::assets_under("assets")? {
        if !asset.path.ends_with(".acaciadata") {
            continue;
        }
        let read = DocumentSession::open_asset(&asset.id, &asset.path).and_then(|document| {
            match document.data_type() {
                EVENT_DATA_TYPE => {
                    let event = document.read()?;
                    documents.events.push((asset.path.clone(), event));
                }
                STATE_GROUP_DATA_TYPE => {
                    let group = document.read()?;
                    documents.state_groups.push((asset.path.clone(), group));
                }
                _ => {}
            }
            Ok(())
        });
        if let Err(reason) = read {
            documents.unreadable.push(format!("{}: {reason}", asset.path));
        }
    }
    Ok(documents)
}

/// The project's events with their paths, and a line for each document that could
/// not be read.
pub fn project_events() -> Result<(PathedEvents, Vec<String>), CatalogError> {
    let documents = project_documents()?;
    Ok((documents.events, documents.unreadable))
}

/// The project's mixer settings, or their defaults while there is no file.
pub fn project_mixer() -> Result<AudioMixerSettings, CatalogError> {
    let context = EditorContext::current()?;
    let root = context.project_root().ok_or(CatalogError::NoProjectOpen)?;
    match std::fs::read(root.join(MIXER_SETTINGS_PATH)) {
        Ok(bytes) => {
            let table = acacia_app::decode_authored_settings_table(&bytes)?;
            Ok(AudioMixerSettings::from_settings_table(&table)?)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(AudioMixerSettings::default()),
        Err(source) => Err(CatalogError::Io {
            path: MIXER_SETTINGS_PATH.into(),
            source,
        }),
    }
}

#[cfg(test)]
#[path = "tests/catalog.rs"]
mod tests;
