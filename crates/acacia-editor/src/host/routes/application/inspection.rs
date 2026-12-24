//! Inspecting the running session through [`InspectionTransport`]: the session
//! it must name, the snapshots a domain answers with, and the commands a domain
//! takes. Queries, commands and payloads are the domain's own bytes and cross
//! here as base64. A request can name a game of Play with `instance`.

use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};
use acacia_inspection::{
    InspectionRecord, InspectionReply, InspectionRequest, InspectionTransport, InspectionUnavailable, PlaySessionId,
};
use base64::{Engine, engine::general_purpose::STANDARD};

use crate::{
    host::{
        route_args::{optional_string_arg, string_arg},
        values::object,
    },
    session::EditorSession,
};

pub(super) fn running_session(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let transport = match inspected(session, request) {
        Ok(transport) => transport,
        Err(response) => return response,
    };
    let running = transport.session().map_or(EditorHostValue::Null, |running| {
        EditorHostValue::String(running.to_string())
    });
    EditorHostResponse::success(Some(object([("session", running)])))
}

pub(super) fn inspect(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let query = optional_string_arg(request, "query").unwrap_or_default();
    let asked = match inspection_request(request, &query) {
        Ok(asked) => asked,
        Err(response) => return response,
    };
    match inspected(session, request) {
        Ok(transport) => reply_response(transport.capture(asked)),
        Err(response) => response,
    }
}

pub(super) fn command(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let command = match string_arg(request, "command") {
        Ok(command) => command,
        Err(response) => return response,
    };
    let asked = match inspection_request(request, &command) {
        Ok(asked) => asked,
        Err(response) => return response,
    };
    match inspected(session, request) {
        Ok(transport) => reply_response(transport.command(asked)),
        Err(response) => response,
    }
}

/// The running game the request names with `instance`. A request without a
/// name asks what the session inspects: the game with the focus, or the remote
/// target it is connected to.
fn inspected<'a>(
    session: &'a mut EditorSession,
    request: &EditorHostRequest,
) -> Result<&'a mut dyn InspectionTransport, EditorHostResponse> {
    let name = match request.arguments.get("instance") {
        None | Some(EditorHostValue::Null) => return Ok(session),
        Some(name) => name.as_str().ok_or_else(|| {
            invalid(format!(
                "Route '{}' requires 'instance' to be the name of a running game.",
                request.api
            ))
        })?,
    };
    session
        .play_game_inspection(name)
        .map_err(|error| EditorHostResponse::error(EditorHostErrorKind::State, error.to_string()))
}

fn inspection_request(request: &EditorHostRequest, encoded: &str) -> Result<InspectionRequest, EditorHostResponse> {
    let session = string_arg(request, "session")?;
    let session = session.parse::<PlaySessionId>().map_err(|_| {
        invalid(format!(
            "Route '{}' requires 'session' to name a session, not '{session}'.",
            request.api
        ))
    })?;
    let query = STANDARD
        .decode(encoded)
        .map_err(|error| invalid(format!("Route '{}' requires base64 bytes: {error}.", request.api)))?;
    Ok(InspectionRequest {
        session,
        domain: string_arg(request, "domain")?,
        query,
    })
}

fn reply_response(reply: InspectionReply) -> EditorHostResponse {
    let value = match reply {
        Ok(snapshot) => object([
            ("status", EditorHostValue::String("ok".to_owned())),
            ("session", EditorHostValue::String(snapshot.session.to_string())),
            ("domain", EditorHostValue::String(snapshot.domain)),
            ("frame", EditorHostValue::U64(snapshot.frame)),
            (
                "records",
                EditorHostValue::List(snapshot.records.iter().map(record_value).collect()),
            ),
        ]),
        Err(unavailable) => object([
            ("status", EditorHostValue::String("unavailable".to_owned())),
            ("reason", EditorHostValue::String(reason(&unavailable).to_owned())),
            ("detail", EditorHostValue::String(unavailable.to_string())),
        ]),
    };
    EditorHostResponse::success(Some(value))
}

fn record_value(record: &InspectionRecord) -> EditorHostValue {
    let identity = &record.identity;
    let optional = |value: Option<EditorHostValue>| value.unwrap_or(EditorHostValue::Null);
    object([
        ("entity", EditorHostValue::String(identity.entity.to_string())),
        (
            "graph",
            optional(
                identity
                    .graph_revision
                    .map(|revision| EditorHostValue::String(revision.graph.to_string())),
            ),
        ),
        (
            "revision",
            optional(
                identity
                    .graph_revision
                    .map(|revision| EditorHostValue::U64(revision.revision)),
            ),
        ),
        ("execution", optional(identity.execution.map(EditorHostValue::U64))),
        (
            "sourceNode",
            optional(
                identity
                    .source_node
                    .map(|node| EditorHostValue::String(node.to_string())),
            ),
        ),
        ("payload", EditorHostValue::String(STANDARD.encode(&record.payload))),
    ])
}

fn reason(unavailable: &InspectionUnavailable) -> &'static str {
    match unavailable {
        InspectionUnavailable::Unsupported => "unsupported",
        InspectionUnavailable::NoSession => "no_session",
        InspectionUnavailable::StaleSession { .. } => "stale_session",
        InspectionUnavailable::SessionEnded { .. } => "session_ended",
        InspectionUnavailable::UnknownDomain { .. } => "unknown_domain",
        InspectionUnavailable::ProviderFailed { .. } => "provider_failed",
    }
}

fn invalid(message: String) -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message)
}
