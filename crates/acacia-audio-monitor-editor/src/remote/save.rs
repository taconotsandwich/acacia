//! Saving is one transaction the author asks for: every row or none, as one undo
//! step, planned against the files as they stand when it runs.

use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use acacia_audio::{AudioEventDefinition, AudioEventInspection};

use acacia_audio_session_editor::catalog::project_events;
use acacia_audio_session_editor::catalog::{MIXER_CATEGORY, MIXER_DATA_TYPE};
use acacia_audio_session_editor::document::{DocumentSession, MIXER_SETTINGS_PATH, UndoGroup, host};

use super::authored::{plan_mixer, set_event_default};
use super::changes::{RemoteChange, Standing};
use super::error::RemoteMixError;
use super::mapping::{RemoteHome, RemoteTarget, RemoteValue};
use super::session::{RemoteSession, Texts};

/// The documents changes are saved to.
pub(super) struct Sources {
    mixer: DocumentSession,
    assets: HashMap<String, DocumentSession>,
}

impl Sources {
    pub(super) fn open() -> Result<Self, String> {
        Ok(Self {
            mixer: DocumentSession::open_settings(MIXER_CATEGORY, MIXER_SETTINGS_PATH, MIXER_DATA_TYPE)
                .map_err(|error| error.to_string())?,
            assets: HashMap::new(),
        })
    }

    fn asset(&mut self, id: &str) -> Result<&mut DocumentSession, Arc<dyn std::error::Error + Send + Sync>> {
        if !self.assets.contains_key(id) {
            let asset = host::asset(id)
                .map_err(|error| Arc::new(error) as Arc<dyn std::error::Error + Send + Sync>)?
                .ok_or_else(|| {
                    Arc::new(io::Error::new(io::ErrorKind::NotFound, format!("Asset {id} is gone.")))
                        as Arc<dyn std::error::Error + Send + Sync>
                })?;
            let document = DocumentSession::open_asset(id, &asset.path)
                .map_err(|error| Arc::new(error) as Arc<dyn std::error::Error + Send + Sync>)?;
            self.assets.insert(id.to_owned(), document);
        }
        self.assets.get_mut(id).ok_or_else(|| {
            Arc::new(io::Error::new(io::ErrorKind::NotFound, format!("Asset {id} is gone.")))
                as Arc<dyn std::error::Error + Send + Sync>
        })
    }

    /// The files of `homes`, caught up with whatever happened to them.
    pub(super) fn texts(&mut self, homes: &[RemoteHome]) -> Result<Texts, String> {
        self.mixer.sync().map_err(|error| error.to_string())?;
        let mut assets = HashMap::new();
        for home in homes {
            let RemoteHome::Asset(id) = home else {
                continue;
            };
            let text = self.asset(id).and_then(|document| {
                document
                    .sync()
                    .map_err(|error| Arc::new(error) as Arc<dyn std::error::Error + Send + Sync>)?;
                Ok(document.text().to_owned())
            });
            assets.insert(id.clone(), text);
        }
        Ok(Texts {
            mixer: self.mixer.text().to_owned(),
            assets,
        })
    }

    fn reload(&mut self) -> Result<(), String> {
        self.assets.clear();
        self.mixer.reload().map_err(|error| error.to_string())
    }

    fn write(&mut self, row: &RemoteChange, label: &str) -> Result<(), String> {
        if let RemoteTarget::EventParameter { asset, parameter, .. } = &row.target {
            let RemoteValue::Number(value) = row.value else {
                return Err(format!("{} holds a number.", row.target.text()));
            };
            let document = self.asset(asset).map_err(|error| error.to_string())?;
            document
                .stage(|event: &mut AudioEventDefinition| {
                    set_event_default(event, parameter, value);
                })
                .map_err(|error| error.to_string())?;
            return if document.save(label).map_err(|error| error.to_string())? {
                Ok(())
            } else {
                Err(reasons(document))
            };
        }
        let edits = plan_mixer(&row.target, &row.value, self.mixer.text())?;
        if self
            .mixer
            .edit_fields(label, &edits)
            .map_err(|error| error.to_string())?
        {
            Ok(())
        } else {
            Err(reasons(&self.mixer))
        }
    }
}

fn reasons(document: &DocumentSession) -> String {
    let reasons: Vec<&str> = document
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.message.as_str())
        .collect();
    format!("{}: {}", document.path(), reasons.join("; "))
}

/// Save `rows`. A row that cannot be saved as asked refuses them all, with
/// nothing written.
pub(super) fn save(session: &RemoteSession, sources: &mut Sources, rows: &[usize]) -> Result<String, String> {
    let texts = sources.texts(&session.homes())?;
    let mut writes = Vec::new();
    for index in rows {
        let row = &session.changes()[*index];
        let number = index + 1;
        match row.standing(texts.of(&row.target.home())) {
            Standing::Pending => writes.push(row),
            Standing::Saved => {}
            Standing::Conflict { .. } => {
                return Err(format!(
                    "Row {number} changed in its file since it was played. Nothing was saved: discard it, or play it again over the file's value."
                ));
            }
            Standing::Blocked(reason) => {
                return Err(format!("Row {number}: {reason} Nothing was saved."));
            }
        }
    }
    if writes.is_empty() {
        return Ok("Nothing to save.".to_owned());
    }
    let label = "Save changes from the game";
    let group = UndoGroup::begin(label).map_err(|error| error.to_string())?;
    let mut written = false;
    let mut failure = None;
    for row in &writes {
        match sources.write(row, label) {
            Ok(()) => written = true,
            Err(reason) => {
                failure = Some(reason);
                break;
            }
        }
    }
    group.end().map_err(|error| error.to_string())?;
    let Some(reason) = failure else {
        return Ok(format!("Saved {} changes as one undo step.", writes.len()));
    };
    if written {
        host::undo().map_err(|error| error.to_string())?;
    }
    sources.reload()?;
    Err(format!("Nothing was saved: {reason}"))
}

/// The asset an event instance plays. An instance carries the name of its
/// definition and nothing more, so the project must hold that name once.
pub(super) fn event_asset(instance: &AudioEventInspection) -> Result<String, RemoteMixError> {
    let name = &instance.name;
    let (events, _) = project_events()?;
    let mut found = events.iter().filter(|(_, event)| event.name == *name);
    let Some((path, _)) = found.next() else {
        return Err(RemoteMixError::MissingEventAsset { name: name.clone() });
    };
    if found.next().is_some() {
        return Err(RemoteMixError::AmbiguousEventAsset { name: name.clone() });
    }
    let asset = host::asset_at_path(path)?;
    let asset = asset.ok_or_else(|| RemoteMixError::MissingEventAssetId { path: path.clone() })?;
    Ok(asset.id)
}
