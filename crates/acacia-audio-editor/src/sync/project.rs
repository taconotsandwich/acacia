//! The events and state groups of the whole project, read as they are saved.

use acacia_audio::{AudioEventDefinition, AudioStateGroup};

use crate::document::{DocumentSession, host};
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
    /// What could not be read, as a line naming the document and why.
    pub(super) unreadable: Vec<String>,
}

pub(super) fn project_documents() -> Result<ProjectDocuments, String> {
    let mut documents = ProjectDocuments::default();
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
