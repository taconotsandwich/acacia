use acacia_core::AssetId;
use acacia_graph::{
    EdgeId, GraphDiagnostic, GraphDocument, GraphElementId, GraphId, GraphSessionId, GroupId, NodeId, NoteId, PortId,
    VariableId,
};
use serde_json::Value;

use super::{
    GraphContextActionExecution, GraphEditOutcome, GraphEditorError, GraphEditorSnapshot, GraphImportState,
    GraphNodeCreateOption, GraphSessionSummary, GraphViewState,
};

pub(super) fn element_kind_and_id(element: GraphElementId) -> (&'static str, String) {
    let kind = match element {
        GraphElementId::Node(_) => "node",
        GraphElementId::Port(_) => "port",
        GraphElementId::Edge(_) => "edge",
        GraphElementId::Variable(_) => "variable",
        GraphElementId::Group(_) => "group",
        GraphElementId::Note(_) => "note",
    };
    (kind, element.value().to_string())
}

pub(super) fn parse_session_id(value: &Value, field: &'static str) -> Result<GraphSessionId, GraphEditorError> {
    let raw = require_str(value, field)?;
    raw.parse::<GraphSessionId>()
        .map_err(|_| GraphEditorError::InvalidSessionId(raw.to_owned()))
}

pub(super) fn parse_asset_id(value: &Value, field: &'static str) -> Result<AssetId, GraphEditorError> {
    let raw = require_str(value, field)?;
    raw.parse::<AssetId>()
        .map_err(|_| GraphEditorError::InvalidAssetId(raw.to_owned()))
}

pub(super) fn decode_snapshot(value: &Value) -> Result<GraphEditorSnapshot, GraphEditorError> {
    let session_id = match value.get("sessionId") {
        None | Some(Value::Null) => None,
        Some(Value::String(raw)) => Some(
            raw.parse::<GraphSessionId>()
                .map_err(|_| GraphEditorError::InvalidSessionId(raw.clone()))?,
        ),
        Some(_) => return Err(GraphEditorError::UnexpectedValue { field: "sessionId" }),
    };
    let asset_id = parse_asset_id(value, "assetId")?;
    let source_path = require_str(value, "sourcePath")?.to_owned();
    let source_hash = require_str(value, "sourceHash")?.to_owned();
    let revision = require_u64(value, "revision")?;
    let document: GraphDocument = decode_json_field(value, "document")?;
    let view = decode_view_state(require_field(value, "view")?)?;
    let diagnostics: Vec<GraphDiagnostic> = decode_json_field(value, "diagnostics")?;
    let import_state = decode_import_state(require_field(value, "importState")?)?;
    let node_create_options = decode_create_options(require_field(value, "nodeCreateOptions")?)?;
    Ok(GraphEditorSnapshot {
        session_id,
        asset_id,
        source_path,
        source_hash,
        revision,
        document,
        view,
        diagnostics,
        import_state,
        node_create_options,
    })
}

pub(super) fn decode_view_state(value: &Value) -> Result<GraphViewState, GraphEditorError> {
    let pan_items = require_array(value, "pan")?;
    if pan_items.len() != 2 {
        return Err(GraphEditorError::UnexpectedValue { field: "pan" });
    }
    let pan = [as_f32(&pan_items[0], "pan")?, as_f32(&pan_items[1], "pan")?];
    let zoom = as_f32(require_field(value, "zoom")?, "zoom")?;
    let selection = require_array(value, "selection")?
        .iter()
        .map(decode_element_id)
        .collect::<Result<Vec<_>, _>>()?;
    let primary = match value.get("primary") {
        None | Some(Value::Null) => None,
        Some(raw) => Some(decode_element_id(raw)?),
    };
    Ok(GraphViewState {
        pan,
        zoom,
        selection,
        primary,
    })
}

pub(super) fn decode_edit_outcome(value: &Value) -> Result<GraphEditOutcome, GraphEditorError> {
    let transaction_id = require_str(value, "transactionId")?.to_owned();
    let revision = require_u64(value, "revision")?;
    let created = require_array(value, "created")?
        .iter()
        .map(decode_element_id)
        .collect::<Result<Vec<_>, _>>()?;
    let affected = require_array(value, "affected")?
        .iter()
        .map(decode_element_id)
        .collect::<Result<Vec<_>, _>>()?;
    let import_state = decode_import_state(require_field(value, "importState")?)?;
    Ok(GraphEditOutcome {
        transaction_id,
        revision,
        created,
        affected,
        import_state,
    })
}

pub(super) fn decode_session_summaries(value: &Value) -> Result<Vec<GraphSessionSummary>, GraphEditorError> {
    require_array(value, "sessions")?
        .iter()
        .map(|entry| {
            Ok(GraphSessionSummary {
                session_id: parse_session_id(entry, "sessionId")?,
                asset_id: parse_asset_id(entry, "assetId")?,
                source_path: require_str(entry, "sourcePath")?.to_owned(),
                domain: require_str(entry, "domain")?.to_owned(),
                revision: require_u64(entry, "revision")?,
                active: require_bool(entry, "active")?,
            })
        })
        .collect()
}

pub(super) fn decode_action_execution(value: &Value) -> Result<GraphContextActionExecution, GraphEditorError> {
    let edit = match value.get("edit") {
        None | Some(Value::Null) => None,
        Some(raw) => Some(decode_edit_outcome(raw)?),
    };
    let open_asset = match value.get("openAsset") {
        None | Some(Value::Null) => None,
        Some(Value::String(raw)) => Some(
            raw.parse::<AssetId>()
                .map_err(|_| GraphEditorError::InvalidAssetId(raw.clone()))?,
        ),
        Some(_) => return Err(GraphEditorError::UnexpectedValue { field: "openAsset" }),
    };
    let reveal_node = match value.get("revealNode") {
        None | Some(Value::Null) => None,
        Some(raw) => {
            let graph = require_str(raw, "graph")?
                .parse::<GraphId>()
                .map_err(|_| GraphEditorError::InvalidElementId(raw["graph"].to_string()))?;
            let node = require_str(raw, "node")?
                .parse::<NodeId>()
                .map_err(|_| GraphEditorError::InvalidElementId(raw["node"].to_string()))?;
            Some((graph, node))
        }
    };
    let message = match value.get("message") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        Some(_) => return Err(GraphEditorError::UnexpectedValue { field: "message" }),
    };
    Ok(GraphContextActionExecution {
        edit,
        open_asset,
        reveal_node,
        message,
    })
}

fn decode_import_state(value: &Value) -> Result<GraphImportState, GraphEditorError> {
    match require_str(value, "status")? {
        "NotAttempted" => Ok(GraphImportState::NotAttempted),
        "Imported" => Ok(GraphImportState::Imported),
        "Failed" => {
            let message = match value.get("message") {
                Some(Value::String(text)) => text.clone(),
                None | Some(Value::Null) => String::new(),
                Some(_) => return Err(GraphEditorError::UnexpectedValue { field: "message" }),
            };
            Ok(GraphImportState::Failed(message))
        }
        _ => Err(GraphEditorError::UnexpectedValue { field: "status" }),
    }
}

fn decode_create_options(value: &Value) -> Result<Vec<GraphNodeCreateOption>, GraphEditorError> {
    let list = value.as_array().ok_or(GraphEditorError::UnexpectedValue {
        field: "nodeCreateOptions",
    })?;
    list.iter()
        .map(|entry| {
            Ok(GraphNodeCreateOption {
                kind: require_str(entry, "kind")?.to_owned(),
                label: require_str(entry, "label")?.to_owned(),
                category: require_str(entry, "category")?.to_owned(),
            })
        })
        .collect()
}

fn decode_element_id(value: &Value) -> Result<GraphElementId, GraphEditorError> {
    let kind = require_str(value, "kind")?;
    let id = require_str(value, "id")?;
    let invalid = || GraphEditorError::InvalidElementId(format!("{kind}:{id}"));
    match kind {
        "node" => id.parse::<NodeId>().map(GraphElementId::Node).map_err(|_| invalid()),
        "port" => id.parse::<PortId>().map(GraphElementId::Port).map_err(|_| invalid()),
        "edge" => id.parse::<EdgeId>().map(GraphElementId::Edge).map_err(|_| invalid()),
        "variable" => id
            .parse::<VariableId>()
            .map(GraphElementId::Variable)
            .map_err(|_| invalid()),
        "group" => id.parse::<GroupId>().map(GraphElementId::Group).map_err(|_| invalid()),
        "note" => id.parse::<NoteId>().map(GraphElementId::Note).map_err(|_| invalid()),
        _ => Err(invalid()),
    }
}

fn require_field<'a>(value: &'a Value, field: &'static str) -> Result<&'a Value, GraphEditorError> {
    value.get(field).ok_or(GraphEditorError::MissingField { field })
}

fn require_str<'a>(value: &'a Value, field: &'static str) -> Result<&'a str, GraphEditorError> {
    require_field(value, field)?
        .as_str()
        .ok_or(GraphEditorError::UnexpectedValue { field })
}

fn require_u64(value: &Value, field: &'static str) -> Result<u64, GraphEditorError> {
    require_field(value, field)?
        .as_u64()
        .ok_or(GraphEditorError::UnexpectedValue { field })
}

fn require_bool(value: &Value, field: &'static str) -> Result<bool, GraphEditorError> {
    require_field(value, field)?
        .as_bool()
        .ok_or(GraphEditorError::UnexpectedValue { field })
}

fn require_array<'a>(value: &'a Value, field: &'static str) -> Result<&'a Vec<Value>, GraphEditorError> {
    require_field(value, field)?
        .as_array()
        .ok_or(GraphEditorError::UnexpectedValue { field })
}

fn as_f32(value: &Value, field: &'static str) -> Result<f32, GraphEditorError> {
    let number = value.as_f64().ok_or(GraphEditorError::UnexpectedValue { field })?;
    let float = number as f32;
    if !float.is_finite() {
        return Err(GraphEditorError::UnexpectedValue { field });
    }
    Ok(float)
}

fn decode_json_field<T: serde::de::DeserializeOwned>(
    value: &Value,
    field: &'static str,
) -> Result<T, GraphEditorError> {
    let raw = require_field(value, field)?;
    serde_json::from_value(raw.clone()).map_err(|error| GraphEditorError::DecodeResponse(Box::new(error)))
}
