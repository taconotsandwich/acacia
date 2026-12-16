//! One open document: the text the file holds, the unsaved edit over it, and
//! the revision that edit was made against.

use serde::{Serialize, de::DeserializeOwned};

use acacia_editor_rs::EditorContext;

use super::DocumentError;
use super::check::{Diagnostic, diagnose};
use super::host::{self, FieldEdit};
use super::stage::{document_table, merge_document};

/// Where a document's text lives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentSource {
    /// A typed `.acaciadata` asset under `assets/`.
    Asset { id: String, path: String },
    /// The project settings file of a category, which changes field by field.
    Settings { category: String, path: String },
}

/// What [`DocumentSession::sync`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncOutcome {
    /// The file still holds the revision the session read.
    Unchanged,
    /// The file moved on and the session, holding no edit, read it again.
    Reloaded,
    /// The file moved on under an unsaved edit, which stays until the author
    /// reloads: nothing overwrites either side silently.
    Conflict,
}

pub struct DocumentSession {
    source: DocumentSource,
    data_type: String,
    saved: String,
    draft: Option<String>,
    revision: String,
    conflict: bool,
    diagnostics: Vec<Diagnostic>,
}

impl DocumentSession {
    /// Open the asset `id`, imported from the project-relative `path`.
    pub fn open_asset(id: &str, path: &str) -> Result<Self, DocumentError> {
        let source = DocumentSource::Asset {
            id: id.into(),
            path: path.into(),
        };
        let saved = read_source(&source)?;
        let data_type = type_header(&saved).ok_or_else(|| DocumentError::MissingTypeHeader { path: path.into() })?;
        Ok(Self {
            revision: source_revision(&source)?,
            source,
            data_type,
            saved,
            draft: None,
            conflict: false,
            diagnostics: Vec::new(),
        })
    }

    /// Open the project settings of `category` in the file at `path`. A file
    /// that does not exist yet opens empty, as data type `data_type`.
    pub fn open_settings(category: &str, path: &str, data_type: &str) -> Result<Self, DocumentError> {
        let source = DocumentSource::Settings {
            category: category.into(),
            path: path.into(),
        };
        Ok(Self {
            saved: read_source(&source)?,
            revision: source_revision(&source)?,
            source,
            data_type: data_type.into(),
            draft: None,
            conflict: false,
            diagnostics: Vec::new(),
        })
    }

    pub fn source(&self) -> &DocumentSource {
        &self.source
    }

    pub fn data_type(&self) -> &str {
        &self.data_type
    }

    /// The document's project-relative path.
    pub fn path(&self) -> &str {
        match &self.source {
            DocumentSource::Asset { path, .. } | DocumentSource::Settings { path, .. } => path,
        }
    }

    /// The document's text, with the unsaved edit if there is one.
    pub fn text(&self) -> &str {
        self.draft.as_deref().unwrap_or(&self.saved)
    }

    pub fn is_dirty(&self) -> bool {
        self.draft.is_some()
    }

    /// Whether the file moved on under an unsaved edit.
    pub fn has_conflict(&self) -> bool {
        self.conflict
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    pub fn report(&mut self, diagnostic: Diagnostic) {
        self.diagnostics.push(diagnostic);
    }

    pub fn clear_diagnostics(&mut self) {
        self.diagnostics.clear();
    }

    /// The document decoded as a `D`.
    pub fn read<D: DeserializeOwned>(&self) -> Result<D, DocumentError> {
        Ok(toml::from_str(self.text())?)
    }

    /// Change the document as a `D`, unsaved. Only what `edit` changes reaches
    /// the text, so comments and the keys `D` does not model survive.
    pub fn stage<D: Serialize + DeserializeOwned>(&mut self, edit: impl FnOnce(&mut D)) -> Result<(), DocumentError> {
        let mut document: D = self.read()?;
        let before = document_table(&document)?;
        edit(&mut document);
        let after = document_table(&document)?;
        let text = merge_document(self.text(), &before, &after)?;
        self.set_text(text);
        Ok(())
    }

    /// Put `value` in the document and save it as one undo step, returning whether
    /// it saved. A change the document's checks refuse leaves the text as it was,
    /// with the reasons in its diagnostics.
    pub fn write<D: Serialize + DeserializeOwned>(&mut self, label: &str, value: D) -> Result<bool, DocumentError> {
        let before = self.text().to_string();
        self.stage(|stored: &mut D| *stored = value)?;
        if self.save(label)? {
            return Ok(true);
        }
        let reasons = self.diagnostics().to_vec();
        self.set_text(before);
        for reason in reasons {
            self.report(reason);
        }
        Ok(false)
    }

    /// Replace the document's text, unsaved.
    pub fn set_text(&mut self, text: String) {
        self.diagnostics.clear();
        self.draft = (text != self.saved).then_some(text);
    }

    /// What the document's checks find in its text, as the document at its path.
    pub fn checked(&self) -> Vec<Diagnostic> {
        diagnose(&self.data_type, self.path(), self.text())
    }

    /// Check the unsaved edit and write it as one undo step labelled `label`.
    /// Returns whether the file now holds the document: when not, the reason
    /// is in [`Self::diagnostics`], and the file and the edit are untouched.
    pub fn save(&mut self, label: &str) -> Result<bool, DocumentError> {
        let DocumentSource::Asset { id, path } = &self.source else {
            return Err(DocumentError::SettingsRequireFieldEdits);
        };
        let Some(draft) = self.draft.clone() else {
            self.diagnostics.clear();
            return Ok(true);
        };
        self.diagnostics = diagnose(&self.data_type, path, &draft);
        if self.diagnostics.iter().any(Diagnostic::is_error) {
            return Ok(false);
        }
        if self.conflict || host::source_revision(id)? != self.revision {
            self.conflict = true;
            self.diagnostics.push(external_change(path));
            return Ok(false);
        }
        match host::write_bytes(path, draft.as_bytes(), label) {
            Ok(_) => {
                self.saved = draft;
                self.draft = None;
                self.revision = source_revision(&self.source)?;
                Ok(true)
            }
            Err(error) => {
                self.diagnostics.push(Diagnostic::error(None, error.to_string()));
                Ok(false)
            }
        }
    }

    /// Apply `edits` to a settings document as one undo step labelled `label`.
    /// Returns whether they applied; when not, the reason is in
    /// [`Self::diagnostics`] and the file is untouched.
    pub fn edit_fields(&mut self, label: &str, edits: &[FieldEdit]) -> Result<bool, DocumentError> {
        let DocumentSource::Settings { category, path } = &self.source else {
            return Err(DocumentError::AssetsRequireTextSave);
        };
        self.diagnostics.clear();
        if self.conflict || host::settings_revision(category)? != self.revision {
            self.conflict = true;
            self.diagnostics.push(external_change(path));
            return Ok(false);
        }
        match host::edit_settings(category, &self.revision, label, edits) {
            Ok(()) => {
                self.saved = read_source(&self.source)?;
                self.revision = source_revision(&self.source)?;
                Ok(true)
            }
            Err(error) => {
                self.diagnostics.push(Diagnostic::error(None, error.to_string()));
                Ok(false)
            }
        }
    }

    /// Drop the unsaved edit and the conflict, and read the file again: the
    /// explicit way out of a conflict.
    pub fn reload(&mut self) -> Result<(), DocumentError> {
        self.saved = read_source(&self.source)?;
        self.revision = source_revision(&self.source)?;
        self.draft = None;
        self.conflict = false;
        self.diagnostics.clear();
        Ok(())
    }

    /// Catch up with a file that may have moved on, through undo, redo or an
    /// edit outside this session.
    pub fn sync(&mut self) -> Result<SyncOutcome, DocumentError> {
        let revision = source_revision(&self.source)?;
        if revision == self.revision {
            return Ok(SyncOutcome::Unchanged);
        }
        if self.draft.is_some() {
            if !self.conflict {
                self.conflict = true;
                self.diagnostics.push(external_change(self.path()));
            }
            return Ok(SyncOutcome::Conflict);
        }
        self.reload()?;
        Ok(SyncOutcome::Reloaded)
    }

    /// Step the editor's history back. An unsaved edit goes first: it is the
    /// newest change, and it has no history entry to replay.
    pub fn undo(&mut self) -> Result<(), DocumentError> {
        if self.draft.take().is_some() {
            self.diagnostics.clear();
            return Ok(());
        }
        host::undo()?;
        self.after_history()
    }

    /// Step the editor's history forward, unless an unsaved edit would be
    /// lost to it.
    pub fn redo(&mut self) -> Result<(), DocumentError> {
        if self.draft.is_some() {
            self.diagnostics.clear();
            self.diagnostics.push(Diagnostic::warning(
                None,
                "Save or undo the unsaved edit before redoing.",
            ));
            return Ok(());
        }
        host::redo()?;
        self.after_history()
    }

    fn after_history(&mut self) -> Result<(), DocumentError> {
        self.reload()
    }
}

fn external_change(path: &str) -> Diagnostic {
    Diagnostic::error(
        None,
        format!("'{path}' changed outside this editor. Reload to take the file as it stands."),
    )
}

fn read_source(source: &DocumentSource) -> Result<String, DocumentError> {
    let bytes = match source {
        DocumentSource::Asset { id, .. } => host::read_bytes(id)?,
        DocumentSource::Settings { path, .. } => {
            let context = EditorContext::current().map_err(DocumentError::EditorContext)?;
            let root = context.project_root().ok_or(DocumentError::NoProjectOpen)?;
            match std::fs::read(root.join(path)) {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
                Err(source) => {
                    return Err(DocumentError::IO {
                        path: path.clone(),
                        source,
                    });
                }
            }
        }
    };
    Ok(String::from_utf8(bytes)?)
}

fn source_revision(source: &DocumentSource) -> Result<String, DocumentError> {
    match source {
        DocumentSource::Asset { id, .. } => host::source_revision(id),
        DocumentSource::Settings { category, .. } => host::settings_revision(category),
    }
}

fn type_header(text: &str) -> Option<String> {
    let table: toml::Table = toml::from_str(text).ok()?;
    table.get("type")?.as_str().map(ToString::to_string)
}

/// Write a new document `name` under `assets/audio/` holding `text`, as one
/// undo step labelled `label`. Returns its asset id and project-relative path.
pub fn create_asset(name: &str, text: &str, label: &str) -> Result<(String, String), DocumentError> {
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ' '))
    {
        return Err(DocumentError::InvalidDocumentName { name: name.into() });
    }
    let path = format!("assets/audio/{name}.acaciadata");
    let context = EditorContext::current().map_err(DocumentError::EditorContext)?;
    let root = context.project_root().ok_or(DocumentError::NoProjectOpen)?;
    if root.join(&path).exists() {
        return Err(DocumentError::AlreadyExists { path });
    }
    let id = host::write_bytes(&path, text.as_bytes(), label)?;
    Ok((id, path))
}

#[cfg(test)]
#[path = "../tests/document/session.rs"]
mod tests;
