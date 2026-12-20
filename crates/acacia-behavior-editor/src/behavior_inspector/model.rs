//! What the Behavior Inspector shows and does, apart from where it is drawn. All of it goes through
//! editor routes, so the panel, a session behind a pipe and a test read the same answers.

use acacia_behavior::authoring::authored_revision;
use acacia_behavior::inspection::{
    BEHAVIOR_COMMAND_PAYLOAD, BEHAVIOR_INSPECTION_DOMAIN, BEHAVIOR_RECORD_PAYLOAD, BehaviorCommand, BehaviorRecord,
};
use acacia_binary::typed_payload;
use acacia_editor_rs::{Value, json};
use acacia_graph::GraphDocument;
use base64::{Engine, engine::general_purpose::STANDARD};

use acacia_graph_editor::inspector_lines::{InspectorLine, InspectorRouteError, InspectorRoutes};

/// Failure inspecting or driving behavior state through editor routes.
#[derive(Debug)]
pub enum BehaviorInspectorError {
    Route(InspectorRouteError),
    MissingPayload,
    DecodeBase64(base64::DecodeError),
    DecodeRecord(acacia_binary::BinaryError),
    EncodeCommand(acacia_binary::BinaryError),
    DecodeDocument(serde_json::Error),
}

impl std::fmt::Display for BehaviorInspectorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Route(source) => write!(f, "{source}"),
            Self::MissingPayload => write!(f, "A record has no payload"),
            Self::DecodeBase64(source) => write!(f, "{source}"),
            Self::DecodeRecord(source) => write!(f, "{source}"),
            Self::EncodeCommand(source) => write!(f, "{source}"),
            Self::DecodeDocument(source) => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for BehaviorInspectorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Route(source) => Some(source),
            Self::DecodeBase64(source) => Some(source),
            Self::DecodeRecord(source) | Self::EncodeCommand(source) => Some(source),
            Self::DecodeDocument(source) => Some(source),
            Self::MissingPayload => None,
        }
    }
}

impl From<InspectorRouteError> for BehaviorInspectorError {
    fn from(source: InspectorRouteError) -> Self {
        Self::Route(source)
    }
}

const PLAY_INSPECTION_SESSION: &str = "Acacia.Editor.Inspection.Play.Session";
const PLAY_INSPECT: &str = "Acacia.Editor.Inspection.Play.Inspect";
const PLAY_INSPECTION_COMMAND: &str = "Acacia.Editor.Inspection.Play.Command";
const FIND_DOCUMENT: &str = "Acacia.Editor.Authoring.Graph.FindDocument";
const REVEAL_NODE: &str = "Acacia.Editor.Authoring.Graph.RevealNode";

const NOT_PLAYING: &str = "Not playing.";

#[derive(Clone, Debug, Eq, PartialEq)]
struct BrainId {
    entity: String,
    instance: u64,
}

/// A line and everything needed to find what it came from, as of the answer it was read from.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InspectorRow {
    pub text: String,
    pub execution: Option<u64>,
    brain: BrainId,
    session: String,
    graph: Option<String>,
    revision: Option<u64>,
    source_node: Option<String>,
}

impl InspectorRow {
    pub fn source_node(&self) -> Option<&str> {
        self.source_node.as_deref()
    }
}

impl InspectorLine for InspectorRow {
    fn text(&self) -> &str {
        &self.text
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InspectorCondition {
    pub text: String,
    pub name: String,
    pub forced: Option<bool>,
    brain: BrainId,
    session: String,
    revision: Option<u64>,
    leaf: u32,
}

impl InspectorLine for InspectorCondition {
    fn text(&self) -> &str {
        &self.text
    }
}

/// What selecting a row came to. Only `Shown` moved the graph view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RowSelection {
    Shown,
    /// The row has no authored node, as for a graph built in code.
    NoSource,
    /// The row was read from a session that is not the running one.
    OldSession,
    /// The document no longer is what the row's brain was compiled from.
    OldRevision,
    /// No Graph asset of the project holds the document.
    NoDocument,
}

impl RowSelection {
    fn notice(self) -> &'static str {
        match self {
            Self::Shown => "",
            Self::NoSource => "This entry has no authored node.",
            Self::OldSession => "This entry is from a Play session that has ended.",
            Self::OldRevision => {
                "This entry is from an older revision of its graph. Enter Play again to see the current one."
            }
            Self::NoDocument => "No Graph asset of this project holds this entry's graph.",
        }
    }
}

#[derive(Debug, Default)]
pub struct BehaviorInspection {
    session: Option<String>,
    status: String,
    notice: String,
    rows: Vec<InspectorRow>,
    history: Vec<InspectorRow>,
    conditions: Vec<InspectorCondition>,
    brain: Option<BrainId>,
}

impl BehaviorInspection {
    pub fn status(&self) -> &str {
        if self.status.is_empty() {
            NOT_PLAYING
        } else {
            &self.status
        }
    }

    /// What became of the last thing asked of the panel.
    pub fn notice(&self) -> &str {
        &self.notice
    }

    /// Brains, active states, running tasks and node statuses.
    pub fn rows(&self) -> &[InspectorRow] {
        &self.rows
    }

    /// What the brains did, newest first.
    pub fn history(&self) -> &[InspectorRow] {
        &self.history
    }

    /// The conditions of the selected brain, or else of the first.
    pub fn conditions(&self) -> &[InspectorCondition] {
        &self.conditions
    }

    pub fn report(&mut self, problem: String) {
        self.notice = problem;
    }

    /// Read the running session. Whatever an earlier session showed goes, so nothing on screen is
    /// older than the session in play.
    pub fn refresh(&mut self, routes: InspectorRoutes<'_>) -> Result<(), BehaviorInspectorError> {
        let running = routes(PLAY_INSPECTION_SESSION, json!({}))?;
        let Some(session) = running["session"].as_str() else {
            self.forget(NOT_PLAYING.to_owned());
            return Ok(());
        };
        if self.session.as_deref() != Some(session) {
            self.forget(String::new());
        }
        let answer = routes(
            PLAY_INSPECT,
            json!({ "session": session, "domain": BEHAVIOR_INSPECTION_DOMAIN }),
        )?;
        if answer["status"] != "ok" {
            self.forget(unavailable(&answer));
            return Ok(());
        }
        self.read(session, &answer)
    }

    /// Show the authored node of a row, if the row still describes the document and session it
    /// came from. A row that does not is refused, and the graph view stays where it is.
    pub fn select(
        &mut self,
        row: &InspectorRow,
        routes: InspectorRoutes<'_>,
    ) -> Result<RowSelection, BehaviorInspectorError> {
        self.brain = Some(row.brain.clone());
        let selection = reveal(row, routes)?;
        self.notice = selection.notice().to_owned();
        Ok(selection)
    }

    /// Move a condition on: live, then forced true, then forced false, then live again.
    pub fn toggle_condition(
        &mut self,
        index: usize,
        routes: InspectorRoutes<'_>,
    ) -> Result<(), BehaviorInspectorError> {
        let Some(condition) = self.conditions.get(index).cloned() else {
            return Ok(());
        };
        let value = match condition.forced {
            None => Some(true),
            Some(true) => Some(false),
            Some(false) => None,
        };
        let command = BehaviorCommand::ForceCondition {
            entity: condition.brain.entity,
            instance: condition.brain.instance,
            revision: condition.revision,
            leaf: condition.leaf,
            value,
        };
        let command =
            typed_payload::encode(BEHAVIOR_COMMAND_PAYLOAD, &command).map_err(BehaviorInspectorError::EncodeCommand)?;
        let answer = routes(
            PLAY_INSPECTION_COMMAND,
            json!({
                "session": condition.session,
                "domain": BEHAVIOR_INSPECTION_DOMAIN,
                "command": STANDARD.encode(command),
            }),
        )?;
        if answer["status"] != "ok" {
            self.notice = unavailable(&answer);
            return Ok(());
        }
        self.notice.clear();
        self.refresh(routes)
    }

    fn forget(&mut self, status: String) {
        *self = Self {
            status,
            ..Self::default()
        };
    }

    fn read(&mut self, session: &str, answer: &Value) -> Result<(), BehaviorInspectorError> {
        let mut rows = Vec::new();
        let mut history = Vec::new();
        let mut brains = Vec::new();
        for record in answer["records"].as_array().into_iter().flatten() {
            let identity = Identity::of(session, record);
            let payload = record["payload"]
                .as_str()
                .ok_or(BehaviorInspectorError::MissingPayload)?;
            let payload = STANDARD.decode(payload).map_err(BehaviorInspectorError::DecodeBase64)?;
            let payload: BehaviorRecord = typed_payload::decode(BEHAVIOR_RECORD_PAYLOAD, &payload)
                .map_err(BehaviorInspectorError::DecodeRecord)?;
            let (instance, text) = line(&payload);
            let row = identity.row(instance, text);
            match payload {
                BehaviorRecord::History { .. } => history.push(row),
                BehaviorRecord::Brain { conditions, .. } => {
                    brains.push((row.brain.clone(), identity.revision, conditions));
                    rows.push(row);
                }
                _ => rows.push(row),
            }
        }
        history.reverse();
        let chosen = brains
            .iter()
            .find(|(brain, ..)| Some(brain) == self.brain.as_ref())
            .or(brains.first());
        self.conditions = chosen.map_or_else(Vec::new, |(brain, revision, conditions)| {
            conditions
                .iter()
                .map(|condition| InspectorCondition {
                    text: match condition.forced {
                        None => format!("{}: live", condition.name),
                        Some(value) => format!("{}: forced {value}", condition.name),
                    },
                    name: condition.name.clone(),
                    forced: condition.forced,
                    brain: brain.clone(),
                    session: session.to_owned(),
                    revision: *revision,
                    leaf: condition.leaf,
                })
                .collect()
        });
        self.status = format!("Frame {}", answer["frame"].as_u64().unwrap_or_default());
        self.session = Some(session.to_owned());
        self.rows = rows;
        self.history = history;
        Ok(())
    }
}

/// The identities of one record of an answer.
struct Identity {
    session: String,
    entity: String,
    graph: Option<String>,
    revision: Option<u64>,
    execution: Option<u64>,
    source_node: Option<String>,
}

impl Identity {
    fn of(session: &str, record: &Value) -> Self {
        let text = |name: &str| record[name].as_str().map(str::to_owned);
        Self {
            session: session.to_owned(),
            entity: text("entity").unwrap_or_default(),
            graph: text("graph"),
            revision: record["revision"].as_u64(),
            execution: record["execution"].as_u64(),
            source_node: text("sourceNode"),
        }
    }

    fn row(&self, instance: u64, text: String) -> InspectorRow {
        InspectorRow {
            text: match self.execution {
                Some(execution) => format!("{text} (execution {execution})"),
                None => text,
            },
            execution: self.execution,
            brain: BrainId {
                entity: self.entity.clone(),
                instance,
            },
            session: self.session.clone(),
            graph: self.graph.clone(),
            revision: self.revision,
            source_node: self.source_node.clone(),
        }
    }
}

fn line(record: &BehaviorRecord) -> (u64, String) {
    match record {
        BehaviorRecord::Brain {
            instance,
            status,
            phase,
            paused,
            ..
        } => {
            let paused = if *paused { ", paused" } else { "" };
            (*instance, format!("Brain {instance}: {status}, {phase}{paused}"))
        }
        BehaviorRecord::State {
            instance,
            region,
            state,
        } => (*instance, format!("  {region}: {state}")),
        BehaviorRecord::Task {
            instance,
            region,
            path,
            leaf,
        } => (*instance, format!("  {region} {path}: {leaf} running")),
        BehaviorRecord::Node {
            instance,
            region,
            path,
            node_kind,
            status,
        } => (*instance, format!("  {region} {path}: {node_kind} {status}")),
        BehaviorRecord::History {
            instance,
            sequence,
            event,
            detail,
            status,
            cause,
        } => {
            let mut text = format!("{sequence} brain {instance}: {event} {detail}");
            for part in [status, cause].into_iter().flatten() {
                text.push(' ');
                text.push_str(part);
            }
            (*instance, text)
        }
    }
}

fn unavailable(answer: &Value) -> String {
    answer["detail"]
        .as_str()
        .unwrap_or("The running session cannot answer.")
        .to_owned()
}

fn reveal(row: &InspectorRow, routes: InspectorRoutes<'_>) -> Result<RowSelection, BehaviorInspectorError> {
    let (Some(graph), Some(revision), Some(node)) = (row.graph.as_deref(), row.revision, row.source_node.as_deref())
    else {
        return Ok(RowSelection::NoSource);
    };
    let running = routes(PLAY_INSPECTION_SESSION, json!({}))?;
    if running["session"].as_str() != Some(row.session.as_str()) {
        return Ok(RowSelection::OldSession);
    }
    let found = routes(FIND_DOCUMENT, json!({ "graph": graph }))?;
    if found.is_null() {
        return Ok(RowSelection::NoDocument);
    }
    let document: GraphDocument =
        serde_json::from_value(found["document"].clone()).map_err(BehaviorInspectorError::DecodeDocument)?;
    if authored_revision(&document) != Some(revision) {
        return Ok(RowSelection::OldRevision);
    }
    routes(REVEAL_NODE, json!({ "graph": graph, "node": node }))?;
    Ok(RowSelection::Shown)
}
