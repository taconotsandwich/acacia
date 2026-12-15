//! The editor routes the audio documents go through, typed. Each call needs
//! the editor context, so it only works inside a window callback.

use acacia_editor_protocol::routes::api;
use acacia_editor_rs::{EditorContext, Value, json};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

use super::DocumentError;

fn invoke(route: &str, arguments: Value) -> Result<Value, DocumentError> {
    EditorContext::current()
        .map_err(DocumentError::Editor)?
        .invoke(route, arguments)
        .map_err(DocumentError::Editor)
}

fn text_reply(route: &'static str, reply: Value) -> Result<String, DocumentError> {
    reply
        .as_str()
        .map(ToString::to_string)
        .ok_or_else(|| DocumentError::UnexpectedReply {
            route,
            expected: "text",
            reply: reply.to_string(),
        })
}

/// What the editor knows about one imported asset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetInfo {
    pub id: String,
    pub name: String,
    pub path: String,
}

fn asset_reply(reply: Value) -> Option<AssetInfo> {
    let text = |key: &str| reply[key].as_str().map(ToString::to_string);
    Some(AssetInfo {
        id: text("id")?,
        name: text("name")?,
        path: text("path")?,
    })
}

/// The asset `id`, or `None` when the project has no such asset.
pub fn asset(id: &str) -> Result<Option<AssetInfo>, DocumentError> {
    invoke(api::ASSETS_EDITOR_ASSETS_GET_ASSET, json!({ "id": id })).map(asset_reply)
}

/// The asset imported from the project-relative `path`, if there is one.
pub fn asset_at_path(path: &str) -> Result<Option<AssetInfo>, DocumentError> {
    invoke(api::ASSETS_EDITOR_ASSETS_GET_ASSET_AT_PATH, json!({ "path": path })).map(asset_reply)
}

/// The assets anywhere under the project folder `folder`.
pub fn assets_under(folder: &str) -> Result<Vec<AssetInfo>, DocumentError> {
    let reply = invoke(
        api::ASSETS_EDITOR_ASSETS_SEARCH,
        json!({ "query": { "folder": folder } }),
    )?;
    Ok(reply["assets"]
        .as_array()
        .map(|assets| assets.iter().cloned().filter_map(asset_reply).collect())
        .unwrap_or_default())
}

/// The whole source of the asset `id`.
pub fn read_bytes(id: &str) -> Result<Vec<u8>, DocumentError> {
    let route = api::ASSETS_EDITOR_ASSETS_READ_BYTES;
    let encoded = text_reply(route, invoke(route, json!({ "id": id }))?)?;
    BASE64
        .decode(encoded)
        .map_err(|source| DocumentError::InvalidBase64 { route, source })
}

/// Replace the file at the project-relative `path` under `assets/` and import
/// it, as one undo step labelled `label`. A failed import leaves the file as
/// it was. Returns the asset's id.
pub fn write_bytes(path: &str, bytes: &[u8], label: &str) -> Result<String, DocumentError> {
    let route = api::ASSETS_EDITOR_ASSETS_WRITE_BYTES;
    let reply = invoke(
        route,
        json!({ "path": path, "bytes": BASE64.encode(bytes), "undoLabel": label }),
    )?;
    text_reply(route, reply)
}

/// The revision of the asset's source file: the digest of its bytes.
pub fn source_revision(id: &str) -> Result<String, DocumentError> {
    let route = api::ASSETS_EDITOR_ASSETS_GET_SOURCE_REVISION;
    text_reply(route, invoke(route, json!({ "id": id }))?)
}

/// The revision of the settings file of `category`.
pub fn settings_revision(category: &str) -> Result<String, DocumentError> {
    let route = api::SETTINGS_SETTINGS_PAGE_GET_REVISION;
    text_reply(route, invoke(route, json!({ "category": category }))?)
}

/// One edit of a settings document by field path, such as `buses[2].name`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldEdit {
    /// Set the value at `path` from its inspector text.
    Set { path: String, value: String },
    /// Append a default element to the array at `path`.
    Add { path: String },
    /// Remove the element at `index` from the array at `path`.
    Remove { path: String, index: usize },
    /// Move an element of the array at `path` from `index` to `to`.
    Move { path: String, index: usize, to: usize },
}

impl FieldEdit {
    pub fn set(path: impl Into<String>, value: impl Into<String>) -> Self {
        Self::Set {
            path: path.into(),
            value: value.into(),
        }
    }

    fn to_route(&self) -> Value {
        match self {
            Self::Set { path, value } => json!({ "path": path, "value": value }),
            Self::Add { path } => json!({ "path": path, "op": "add" }),
            Self::Remove { path, index } => {
                json!({ "path": path, "op": "remove", "index": index })
            }
            Self::Move { path, index, to } => {
                json!({ "path": path, "op": "move", "index": index, "to": to })
            }
        }
    }
}

/// Apply `edits` to the settings of `category` as one undo step, refused
/// unless the file still holds `revision`.
pub fn edit_settings(category: &str, revision: &str, label: &str, edits: &[FieldEdit]) -> Result<(), DocumentError> {
    let edits: Vec<Value> = edits.iter().map(FieldEdit::to_route).collect();
    invoke(
        api::SETTINGS_SETTINGS_PAGE_EDIT_FIELDS,
        json!({ "category": category, "revision": revision, "undoLabel": label, "edits": edits }),
    )
    .map(|_| ())
}

pub fn undo() -> Result<(), DocumentError> {
    invoke(api::UNDO_EDITOR_UNDO_UNDO, json!({})).map(|_| ())
}

pub fn redo() -> Result<(), DocumentError> {
    invoke(api::UNDO_EDITOR_UNDO_REDO, json!({})).map(|_| ())
}

/// Everything recorded between [`UndoGroup::begin`] and the group's end lands
/// in one undo step. Groups nest, and one that records nothing makes no step.
/// A group must end inside the callback that began it: dropping it ends it.
pub struct UndoGroup {
    id: Option<u64>,
}

impl UndoGroup {
    pub fn begin(label: &str) -> Result<Self, DocumentError> {
        let route = api::UNDO_EDITOR_UNDO_BEGIN_OPERATION_SCOPE;
        let reply = invoke(route, json!({ "label": label }))?;
        let id = reply.as_u64().ok_or_else(|| DocumentError::UnexpectedReply {
            route,
            expected: "a scope id",
            reply: reply.to_string(),
        })?;
        Ok(Self { id: Some(id) })
    }

    pub fn end(mut self) -> Result<(), DocumentError> {
        self.finish()
    }

    fn finish(&mut self) -> Result<(), DocumentError> {
        match self.id.take() {
            Some(id) => invoke(api::UNDO_EDITOR_UNDO_END_OPERATION_SCOPE, json!({ "id": id })).map(|_| ()),
            None => Ok(()),
        }
    }
}

impl Drop for UndoGroup {
    fn drop(&mut self) {
        // The session closes and reports a scope left open past its callback.
        let _ = self.finish();
    }
}

#[cfg(test)]
#[path = "../tests/document/host.rs"]
mod tests;
