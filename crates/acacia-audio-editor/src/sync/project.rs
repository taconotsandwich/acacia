//! The events of the whole project, read as they are saved.

use acacia_audio::AudioEventDefinition;

use crate::document::{DocumentSession, host};
use crate::event::EVENT_DATA_TYPE;

#[derive(Default)]
pub(super) struct ProjectDocuments {
    /// Each event with its path.
    pub(super) events: Vec<(String, AudioEventDefinition)>,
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
            if document.data_type() != EVENT_DATA_TYPE {
                return Ok(None);
            }
            document.read::<AudioEventDefinition>().map(Some)
        });
        match read {
            Ok(Some(event)) => documents.events.push((asset.path, event)),
            Ok(None) => {}
            Err(reason) => documents
                .unreadable
                .push(format!("{}: {reason}", asset.path)),
        }
    }
    Ok(documents)
}
