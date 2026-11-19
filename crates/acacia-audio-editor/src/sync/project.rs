//! The events, state groups and mixer of the whole project, read as they are saved.

use acacia_app::SettingsProvider;
use acacia_audio::{AudioConfig, AudioEventDefinition, AudioStateGroup};
use acacia_editor_rs::EditorContext;

use crate::document::{DocumentSession, MIXER_SETTINGS_PATH, host};
use crate::event::EVENT_DATA_TYPE;

pub(super) const STATE_GROUP_DATA_TYPE: &str = "acacia.audio.audiostategroup";

/// Events, each with the path of its document.
pub(crate) type PathedEvents = Vec<(String, AudioEventDefinition)>;

#[derive(Default)]
pub(super) struct ProjectDocuments {
    /// Each event with its path.
    pub(super) events: PathedEvents,
    /// Each state group with its path.
    pub(super) state_groups: Vec<(String, AudioStateGroup)>,
    /// The mixer settings, or their defaults while there is no file.
    pub(super) mixer: AudioConfig,
    /// What could not be read, as a line naming the document and why.
    pub(super) unreadable: Vec<String>,
}

pub(super) fn project_documents() -> Result<ProjectDocuments, String> {
    let mut documents = ProjectDocuments::default();
    match project_mixer() {
        Ok(mixer) => documents.mixer = mixer,
        Err(reason) => documents
            .unreadable
            .push(format!("{MIXER_SETTINGS_PATH}: {reason}")),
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
            documents
                .unreadable
                .push(format!("{}: {reason}", asset.path));
        }
    }
    Ok(documents)
}

/// The project's events with their paths, and a line for each document that could
/// not be read.
pub(crate) fn project_events() -> Result<(PathedEvents, Vec<String>), String> {
    let documents = project_documents()?;
    Ok((documents.events, documents.unreadable))
}

/// The project's mixer settings, or their defaults while there is no file.
pub(super) fn project_mixer() -> Result<AudioConfig, String> {
    let context = EditorContext::current()?;
    let root = context.project_root().ok_or("No project is open")?;
    match std::fs::read(root.join(MIXER_SETTINGS_PATH)) {
        Ok(bytes) => {
            let table = acacia_app::decode_authored_settings_table(&bytes)?;
            AudioConfig::from_settings_table(&table).map_err(|error| error.to_string())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(AudioConfig::default()),
        Err(error) => Err(error.to_string()),
    }
}
