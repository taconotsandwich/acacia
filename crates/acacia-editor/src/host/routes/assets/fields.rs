//! Edits of a typed data asset's fields by path, as one undo step.

use std::collections::BTreeMap;

use crate::host::{command_response, optional_string_arg, string_arg};
use crate::project::DataFieldEdit;
use crate::session::EditorSession;
use crate::state::ComponentArrayOp;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

impl EditorSession {
    pub(super) fn edit_asset_fields_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let label = match string_arg(request, "undoLabel") {
            Ok(label) => label,
            Err(response) => return response,
        };
        let revision = match optional_string_arg(request, "revision")
            .map(|revision| revision.parse::<acacia_asset::Sha256Digest>())
            .transpose()
        {
            Ok(revision) => revision,
            Err(error) => return invalid(request, format!("'revision' is not a SHA-256: {error}")),
        };
        let Some(EditorHostValue::List(items)) = request.arguments.get("edits") else {
            return invalid(request, "requires list argument 'edits'".to_string());
        };
        let parsed = match items
            .iter()
            .map(RouteEdit::parse)
            .collect::<Result<Vec<_>, _>>()
        {
            Ok(parsed) => parsed,
            Err(message) => return invalid(request, message),
        };
        let edits = parsed.iter().map(RouteEdit::edit).collect::<Vec<_>>();
        command_response(
            self.edit_asset_fields(&id, revision.as_ref(), &label, &edits),
            None,
        )
    }
}

/// One item of the `edits` argument.
pub(in crate::host) struct RouteEdit {
    path: String,
    action: RouteAction,
}

enum RouteAction {
    Set(String),
    Array(ComponentArrayOp),
}

impl RouteEdit {
    pub(in crate::host) fn parse(item: &EditorHostValue) -> Result<Self, String> {
        let EditorHostValue::Object(fields) = item else {
            return Err("requires every 'edits' item to be an object".to_string());
        };
        let path = fields
            .get("path")
            .and_then(EditorHostValue::as_str)
            .ok_or("requires every edit to name a 'path'")?
            .to_string();
        let value = fields.get("value").and_then(EditorHostValue::as_str);
        let op = fields.get("op").and_then(EditorHostValue::as_str);
        let action = match (value, op) {
            (Some(value), None) => RouteAction::Set(value.to_string()),
            (None, Some("add")) => RouteAction::Array(ComponentArrayOp::Insert),
            (None, Some("remove")) => {
                RouteAction::Array(ComponentArrayOp::Remove(index(fields, "index", &path)?))
            }
            (None, Some("move")) => RouteAction::Array(ComponentArrayOp::Move {
                from: index(fields, "index", &path)?,
                to: index(fields, "to", &path)?,
            }),
            _ => {
                return Err(format!(
                    "requires the edit of '{path}' to give a 'value' or an 'op' of add, remove or move"
                ));
            }
        };
        Ok(Self { path, action })
    }

    pub(in crate::host) fn edit(&self) -> DataFieldEdit<'_> {
        match &self.action {
            RouteAction::Set(value) => DataFieldEdit::Set {
                path: &self.path,
                value,
            },
            RouteAction::Array(op) => DataFieldEdit::Array {
                path: &self.path,
                op: *op,
            },
        }
    }
}

fn index(
    fields: &BTreeMap<String, EditorHostValue>,
    name: &str,
    path: &str,
) -> Result<usize, String> {
    match fields.get(name) {
        Some(EditorHostValue::U64(value)) => usize::try_from(*value).ok(),
        Some(EditorHostValue::I64(value)) => usize::try_from(*value).ok(),
        _ => None,
    }
    .ok_or_else(|| format!("requires the edit of '{path}' to give '{name}' as an index"))
}

pub(in crate::host) fn invalid(request: &EditorHostRequest, message: String) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::InvalidArguments,
        format!("Route '{}' {message}.", request.api),
    )
}
