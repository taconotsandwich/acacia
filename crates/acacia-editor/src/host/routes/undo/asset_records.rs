//! Record for the asset kinds: each hands the session an edit the caller
//! already made to the project's files, which the session checks and
//! journals. A kind no record knows ends here.

use std::collections::BTreeMap;

use acacia_editor_protocol::{EditorHostResponse, EditorHostValue};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;

use crate::{
    host::{
        route_args::{object_list_string_field, object_string_field},
        values::command_response,
    },
    project::RecordedAssetPlace,
    session::{EditorCommandResult, EditorSession},
};

use super::operations::{import_arguments, invalid, required_string};

/// Record the asset edit of `kind` that `fields` describe as one undo step
/// labelled `label`, or refuse a `kind` that is no operation kind.
pub(super) fn record_asset_edit(
    session: &mut EditorSession,
    fields: &BTreeMap<String, EditorHostValue>,
    kind: &str,
    label: &str,
) -> EditorHostResponse {
    match recorded(session, fields, kind, label) {
        Ok(result) => command_response(result, None),
        Err(response) => response,
    }
}

fn recorded(
    session: &mut EditorSession,
    fields: &BTreeMap<String, EditorHostValue>,
    kind: &str,
    label: &str,
) -> Result<EditorCommandResult, EditorHostResponse> {
    let text = |name: &str| required_string(fields, kind, name);
    let labels = |name: &str| {
        object_list_string_field(fields, name)
            .ok_or_else(|| invalid(format!("Editor operation '{kind}' requires string list '{name}'.")))
    };
    Ok(match kind {
        "ImportAsset" => {
            let (path, force) = import_arguments(fields, kind)?;
            session.record_asset_import(&path, force, label)
        }
        "ReimportAsset" => session.record_asset_reimport(&text("asset")?, label),
        "RenameAsset" => {
            let (asset, previous, new) = (text("asset")?, text("previousName")?, text("newName")?);
            let place = RecordedAssetPlace::Name {
                previous: &previous,
                new: &new,
            };
            session.record_asset_place(&asset, place, label)
        }
        "MoveAsset" => {
            let (asset, previous, new) = (text("asset")?, text("previousFolder")?, text("newFolder")?);
            let place = RecordedAssetPlace::Folder {
                previous: &previous,
                new: &new,
            };
            session.record_asset_place(&asset, place, label)
        }
        "DeleteAsset" => {
            let (asset, path) = (text("asset")?, text("path")?);
            session.record_asset_delete(&asset, &path, &previous_bytes(fields, kind)?, label)
        }
        "SetAssetLabels" => {
            let asset = text("asset")?;
            session.record_asset_labels(&asset, labels("previousLabels")?, labels("newLabels")?, label)
        }
        _ => return Err(invalid(format!("Editor operation kind '{kind}' is unknown."))),
    })
}

/// The bytes the deleted source held, which Record keeps for undo.
fn previous_bytes(fields: &BTreeMap<String, EditorHostValue>, kind: &str) -> Result<Vec<u8>, EditorHostResponse> {
    let encoded = object_string_field(fields, "previousBytes").ok_or_else(|| {
        invalid(format!(
            "Record of editor operation '{kind}' requires 'previousBytes': the bytes the file held before the edit."
        ))
    })?;
    BASE64.decode(encoded).map_err(|error| {
        invalid(format!(
            "Editor operation '{kind}' has a 'previousBytes' that is not base64: {error}."
        ))
    })
}
