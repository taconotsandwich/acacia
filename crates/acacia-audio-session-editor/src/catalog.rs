//! The events, state groups and mixer of the whole project, read as they are saved.

use acacia_app::{SettingsDecodeError, SettingsError, SettingsProvider};
use acacia_audio::{AudioEventDefinition, AudioMixerSettings, AudioStateGroup};
use acacia_editor_rs::{EditorContext, EditorContextError};

use crate::document::{DocumentError, DocumentSession, MIXER_SETTINGS_PATH, host};

/// Failure when reading audio documents or mixer settings from the open project.
#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error("{0}")]
    EditorContext(#[from] EditorContextError),
    #[error("No project is open")]
    NoProjectOpen,
    #[error("{0}")]
    Document(#[from] DocumentError),
    #[error("{source}")]
    IO {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{0}")]
    SettingsTable(#[from] SettingsDecodeError),
    #[error("{0}")]
    Settings(#[from] SettingsError),
}

pub const EVENT_DATA_TYPE: &str = "acacia.audio.audioevent";
pub const SNAPSHOT_DATA_TYPE: &str = "acacia.audio.audiosnapshot";
pub const STATE_GROUP_DATA_TYPE: &str = "acacia.audio.audiostategroup";
pub const MIXER_DATA_TYPE: &str = "acacia.audio.audiomixersettings";
/// The settings category of the project's mixer.
pub const MIXER_CATEGORY: &str = "audio_mixer";

/// The mixer `text` declares. A missing file reads as an empty text, and means
/// the engine's default mixer.
pub fn load_mixer(text: &str) -> Result<AudioMixerSettings, CatalogError> {
    let table = acacia_app::decode_authored_settings_table(text.as_bytes())?;
    Ok(AudioMixerSettings::from_settings_table(&table)?)
}

/// Events, each with the path of its document.
pub type PathedEvents = Vec<(String, AudioEventDefinition)>;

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
        Err(source) => Err(CatalogError::IO {
            path: MIXER_SETTINGS_PATH.into(),
            source,
        }),
    }
}

#[cfg(test)]
#[path = "tests/catalog.rs"]
mod tests;
