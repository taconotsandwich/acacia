//! What the Animation Inspector shows and does, apart from where it is drawn. All of it goes through
//! editor routes, so the panel, a session behind a pipe and a test read the same answers.

use std::collections::HashMap;

use acacia_animation3d::inspection::{AnimationEntryTarget, AnimatorInspection, TransitionInspection};
use acacia_core::__private::playback::handle_value;
use acacia_core::AssetId;
use acacia_core::playback::{
    PlaybackContribution, PlaybackHandle, PlaybackHistoryEntry, PlaybackHistoryEvent, PlaybackRow,
};
use acacia_editor_rs::{Value, json};
use serde_json::from_value;

use acacia_graph_editor::inspector_lines::{InspectorLine, InspectorRouteError, InspectorRoutes};

/// Failure inspecting or driving animation state through editor routes.
#[derive(Debug)]
pub enum AnimationInspectorError {
    Route(InspectorRouteError),
    MissingSource,
    MissingEntity,
    Decode(serde_json::Error),
}

impl std::fmt::Display for AnimationInspectorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Route(source) => write!(f, "{source}"),
            Self::MissingSource => write!(f, "A reading names no source"),
            Self::MissingEntity => write!(f, "An entry names no entity"),
            Self::Decode(source) => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for AnimationInspectorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Route(source) => Some(source),
            Self::Decode(source) => Some(source),
            Self::MissingSource | Self::MissingEntity => None,
        }
    }
}

impl From<InspectorRouteError> for AnimationInspectorError {
    fn from(source: InspectorRouteError) -> Self {
        Self::Route(source)
    }
}

impl From<serde_json::Error> for AnimationInspectorError {
    fn from(source: serde_json::Error) -> Self {
        Self::Decode(source)
    }
}

const INSPECT: &str = "Acacia.Editor.Authoring.Animation.Inspect";
const REVEAL_ENTRY: &str = "Acacia.Editor.Authoring.Animation.RevealEntry";
const OPEN_PREVIEW: &str = "Acacia.Editor.Authoring.Animation.OpenPreview";
const STEP_PREVIEW: &str = "Acacia.Editor.Authoring.Animation.StepPreview";
const PLAY_PREVIEW_STATE: &str = "Acacia.Editor.Authoring.Animation.PlayPreviewState";
const CLOSE_PREVIEW: &str = "Acacia.Editor.Authoring.Animation.ClosePreview";
const INTERRUPT_PREVIEW: &str = "Acacia.Editor.Authoring.Animation.InterruptPreview";

const NOTHING_RUNNING: &str = "Nothing is running. Enter Play, preview the open graph, or show a sprite clip.";
/// How long a state asked of a preview blends in, so its transition can be stepped through.
const PREVIEW_FADE: f32 = 0.25;

/// A line and what it leads to, as of the reading it came from.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AnimationRow {
    pub text: String,
    target: Option<AnimationEntryTarget>,
    source: String,
}

impl AnimationRow {
    pub fn target(&self) -> Option<AnimationEntryTarget> {
        self.target
    }
}

impl InspectorLine for AnimationRow {
    fn text(&self) -> &str {
        &self.text
    }
}

/// A state of a previewed channel, to play.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreviewState {
    pub text: String,
    channel: u32,
    state: u16,
}

impl InspectorLine for PreviewState {
    fn text(&self) -> &str {
        &self.text
    }
}

/// What selecting a row came to. Only `Shown` moved anything.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntrySelection {
    Shown,
    /// The row leads nowhere, as for a parameter.
    NoTarget,
    /// The row was read from a session or preview that is not the running one.
    OldSession,
    /// The document no longer is what the row's graph was compiled from.
    OldRevision,
    /// No node of the document became the one the row names.
    NoNode,
    /// The editor could not reach it, and said why.
    Refused,
}

impl EntrySelection {
    fn notice(self) -> &'static str {
        match self {
            Self::Shown | Self::Refused => "",
            Self::NoTarget => "This entry has nothing authored to show.",
            Self::OldSession => "This entry is from a session that has ended.",
            Self::OldRevision => {
                "This entry is from an older revision of its graph. Run it again to see the current one."
            }
            Self::NoNode => "No node of the authored graph became this entry.",
        }
    }
}

#[derive(Debug, Default)]
pub struct AnimationInspection {
    source: Option<String>,
    status: String,
    notice: String,
    preview_states: Vec<PreviewState>,
    playback: Vec<AnimationRow>,
    blending: Vec<AnimationRow>,
    pose_graph: Vec<AnimationRow>,
    history: Vec<AnimationRow>,
}

impl AnimationInspection {
    pub fn status(&self) -> &str {
        if self.status.is_empty() {
            NOTHING_RUNNING
        } else {
            &self.status
        }
    }

    /// What became of the last thing asked of the panel.
    pub fn notice(&self) -> &str {
        &self.notice
    }

    /// The states the open preview can be told to play.
    pub fn preview_states(&self) -> &[PreviewState] {
        &self.preview_states
    }

    /// Owner, asset, handle, time, phase, progress and result of every playback.
    pub fn playback(&self) -> &[AnimationRow] {
        &self.playback
    }

    /// Weights, outgoing contributions, and how far transitions are and whether they cut in.
    pub fn blending(&self) -> &[AnimationRow] {
        &self.blending
    }

    /// The source nodes that ran, channel states and parameter values.
    pub fn pose_graph(&self) -> &[AnimationRow] {
        &self.pose_graph
    }

    /// Starts, transitions, ends and teardown, newest first.
    pub fn history(&self) -> &[AnimationRow] {
        &self.history
    }

    pub fn report(&mut self, problem: String) {
        self.notice = problem;
    }

    /// Read what is running. Whatever an earlier source showed goes, so nothing on screen is older
    /// than the source it says it is.
    pub fn refresh(&mut self, routes: InspectorRoutes<'_>) -> Result<(), AnimationInspectorError> {
        let answer = routes(INSPECT, json!({}))?;
        match answer["status"].as_str() {
            Some("ok") => self.read(&answer),
            Some("none") => {
                self.forget(String::new());
                Ok(())
            }
            _ => {
                self.forget(refusal(&answer));
                Ok(())
            }
        }
    }

    /// Show what a row leads to, if it still describes the source and document it came from. A row
    /// that does not is refused, and the view stays where it is.
    pub fn select(
        &mut self,
        row: &AnimationRow,
        routes: InspectorRoutes<'_>,
    ) -> Result<EntrySelection, AnimationInspectorError> {
        let Some(target) = row.target else {
            self.notice = EntrySelection::NoTarget.notice().to_owned();
            return Ok(EntrySelection::NoTarget);
        };
        let answer = routes(REVEAL_ENTRY, json!({ "source": row.source, "target": target }))?;
        let selection = match (answer["status"].as_str(), answer["reason"].as_str()) {
            (Some("ok"), _) => EntrySelection::Shown,
            (_, Some("stale_session")) => EntrySelection::OldSession,
            (_, Some("stale_graph")) => EntrySelection::OldRevision,
            (_, Some("node_not_authored")) => EntrySelection::NoNode,
            _ => EntrySelection::Refused,
        };
        self.notice = match selection {
            EntrySelection::Refused => refusal(&answer),
            selection => selection.notice().to_owned(),
        };
        Ok(selection)
    }

    /// Preview the graph open in the editor, in place of any open preview.
    pub fn open_preview(&mut self, routes: InspectorRoutes<'_>) -> Result<(), AnimationInspectorError> {
        self.act(OPEN_PREVIEW, json!({}), routes)
    }

    pub fn step_preview(&mut self, delta: f32, routes: InspectorRoutes<'_>) -> Result<(), AnimationInspectorError> {
        self.act(STEP_PREVIEW, json!({ "delta": delta }), routes)
    }

    pub fn play_preview_state(
        &mut self,
        index: usize,
        routes: InspectorRoutes<'_>,
    ) -> Result<(), AnimationInspectorError> {
        let Some(state) = self.preview_states.get(index).cloned() else {
            return Ok(());
        };
        self.act(
            PLAY_PREVIEW_STATE,
            json!({ "channel": state.channel, "state": state.state, "fade": PREVIEW_FADE }),
            routes,
        )
    }

    /// End what the open preview plays, keeping the preview to read how it ended.
    pub fn interrupt_preview(&mut self, routes: InspectorRoutes<'_>) -> Result<(), AnimationInspectorError> {
        self.act(INTERRUPT_PREVIEW, json!({}), routes)
    }

    pub fn close_preview(&mut self, routes: InspectorRoutes<'_>) -> Result<(), AnimationInspectorError> {
        self.act(CLOSE_PREVIEW, json!({}), routes)
    }

    fn act(
        &mut self,
        route: &str,
        arguments: Value,
        routes: InspectorRoutes<'_>,
    ) -> Result<(), AnimationInspectorError> {
        let answer = routes(route, arguments)?;
        self.refresh(routes)?;
        self.notice = if answer["status"] == "ok" {
            String::new()
        } else {
            refusal(&answer)
        };
        Ok(())
    }

    fn forget(&mut self, status: String) {
        let notice = std::mem::take(&mut self.notice);
        *self = Self {
            notice: if self.source.is_some() { String::new() } else { notice },
            status,
            ..Self::default()
        };
    }

    fn read(&mut self, answer: &Value) -> Result<(), AnimationInspectorError> {
        let source = answer["source"]
            .as_str()
            .ok_or(AnimationInspectorError::MissingSource)?;
        if self.source.as_deref() != Some(source) {
            self.notice.clear();
        }
        let previewing = answer["previewing"] == true;
        let frame = answer["frame"].as_u64().unwrap_or_default();
        let animators: Vec<(String, AnimatorInspection)> =
            entities(answer, "animators", |entry| from_value(entry["inspection"].clone()))?;
        let sprites: Vec<(String, Vec<PlaybackRow>)> =
            entities(answer, "sprites", |entry| from_value(entry["playbacks"].clone()))?;
        let history: Vec<PlaybackHistoryEntry> = from_value(answer["history"].clone())?;

        let reading = Reading { source };
        let mut playback = Vec::new();
        let mut blending = Vec::new();
        let mut pose_graph = Vec::new();
        let mut preview_states = Vec::new();
        for (entity, inspection) in &animators {
            let entity = short(entity);
            for row in &inspection.playbacks {
                playback.push(reading.row(playback_line(&entity, row), inspection.row_target(row)));
            }
            blending.extend(reading.blending(&entity, inspection));
            pose_graph.extend(reading.pose_graph(&entity, inspection));
            if previewing {
                preview_states.extend(states(inspection));
            }
        }
        for (entity, rows) in &sprites {
            let entity = short(entity);
            for row in rows {
                let target = row.asset.map(AnimationEntryTarget::Asset);
                playback.push(reading.row(playback_line(&entity, row), target));
            }
        }

        self.status = if previewing {
            format!("Previewing, frame {frame}")
        } else {
            format!("Playing, frame {frame}")
        };
        self.source = Some(source.to_owned());
        self.preview_states = preview_states;
        self.playback = playback;
        self.blending = blending;
        self.pose_graph = pose_graph;
        self.history = reading.history(&history, &animators);
        Ok(())
    }
}

/// The source every row of one answer came from.
struct Reading<'a> {
    source: &'a str,
}

impl Reading<'_> {
    fn row(&self, text: String, target: Option<AnimationEntryTarget>) -> AnimationRow {
        AnimationRow {
            text,
            target,
            source: self.source.to_owned(),
        }
    }

    fn blending(&self, entity: &str, inspection: &AnimatorInspection) -> Vec<AnimationRow> {
        let blending = &inspection.blending;
        let mut rows = Vec::new();
        for clip in &blending.clips {
            rows.push(self.row(
                format!(
                    "{entity} clip {}: weight {:.2} at {:.2}s",
                    short(&clip.clip.to_string()),
                    clip.weight,
                    clip.time
                ),
                Some(AnimationEntryTarget::Asset(clip.clip)),
            ));
        }
        for montage in &blending.montages {
            rows.push(self.row(
                format!(
                    "{entity} montage {} on {}, handle {}: weight {:.2}",
                    short(&montage.montage.to_string()),
                    montage.slot,
                    handle_value(montage.handle),
                    montage.weight
                ),
                Some(AnimationEntryTarget::Asset(montage.montage)),
            ));
        }
        for outgoing in &blending.outgoing {
            let weight = outgoing
                .weight
                .map_or_else(|| "shared".to_owned(), |weight| format!("{weight:.2}"));
            rows.push(self.row(
                format!(
                    "{entity} outgoing handle {}, {}: weight {weight}",
                    handle_value(outgoing.handle),
                    asset_text(outgoing.asset)
                ),
                outgoing.asset.map(AnimationEntryTarget::Asset),
            ));
        }
        for transition in &blending.transitions {
            let target = transition.source_node.and_then(|node| inspection.node_target(node));
            rows.push(self.row(transition_line(entity, transition), target));
        }
        rows
    }

    fn pose_graph(&self, entity: &str, inspection: &AnimatorInspection) -> Vec<AnimationRow> {
        let pose_graph = &inspection.pose_graph;
        let mut rows = vec![self.row(
            format!("{entity} speed {:.2}, LOD {}", pose_graph.speed, pose_graph.lod_level),
            None,
        )];
        for node in &pose_graph.active_nodes {
            rows.push(self.row(
                format!("{entity} node {}: {}", node.source_node, node.kind),
                inspection.node_target(node.source_node),
            ));
        }
        for channel in &pose_graph.channels {
            let time = channel
                .normalized_time
                .map_or_else(String::new, |time| format!(" at {time:.2}"));
            rows.push(self.row(
                format!("{entity} channel {}: {}{time}", channel.channel, channel.state_name),
                channel.source_node.and_then(|node| inspection.node_target(node)),
            ));
        }
        for parameter in &pose_graph.parameters {
            rows.push(self.row(
                format!("{entity} {} = {}", parameter.name, parameter_text(&parameter.value)),
                None,
            ));
        }
        rows
    }

    fn history(
        &self,
        history: &[PlaybackHistoryEntry],
        animators: &[(String, AnimatorInspection)],
    ) -> Vec<AnimationRow> {
        let mut started: HashMap<(String, PlaybackHandle), AssetId> = HashMap::new();
        let mut rows = Vec::with_capacity(history.len());
        for entry in history {
            let entity = entry.entity.to_string();
            let inspection = animators
                .iter()
                .find(|(animator, _)| *animator == entity)
                .map(|(_, inspection)| inspection);
            let channel_target = |channel: u32| {
                let inspection = inspection?;
                let channel = inspection
                    .pose_graph
                    .channels
                    .iter()
                    .find(|inspected| inspected.channel == channel)?;
                inspection.node_target(channel.source_node?)
            };
            let who = format!("{} {}", entry.frame, short(&entity));
            let (text, target) = match &entry.event {
                PlaybackHistoryEvent::Started { handle, owner, asset } => {
                    if let Some(asset) = asset {
                        started.insert((entity.clone(), *handle), *asset);
                    }
                    (
                        format!(
                            "{who} started handle {}, owner {}, {}",
                            handle_value(*handle),
                            owner.value(),
                            asset_text(*asset)
                        ),
                        asset.map(AnimationEntryTarget::Asset),
                    )
                }
                PlaybackHistoryEvent::Ended { handle, result } => (
                    format!("{who} ended handle {}: {result:?}", handle_value(*handle)),
                    started
                        .get(&(entity.clone(), *handle))
                        .copied()
                        .map(AnimationEntryTarget::Asset),
                ),
                PlaybackHistoryEvent::TransitionStarted { channel, from, to } => (
                    format!("{who} channel {channel}: {from} to {to}"),
                    channel_target(*channel),
                ),
                PlaybackHistoryEvent::TransitionInterrupted { channel, from, to } => (
                    format!("{who} channel {channel}: {from} to {to} cut short"),
                    channel_target(*channel),
                ),
                PlaybackHistoryEvent::TransitionFinished { channel, state } => (
                    format!("{who} channel {channel}: now {state}"),
                    channel_target(*channel),
                ),
                PlaybackHistoryEvent::TornDown => (format!("{who} torn down"), None),
            };
            rows.push(self.row(text, target));
        }
        rows.reverse();
        rows
    }
}

fn states(inspection: &AnimatorInspection) -> Vec<PreviewState> {
    inspection
        .pose_graph
        .channels
        .iter()
        .flat_map(|channel| {
            channel
                .states
                .iter()
                .enumerate()
                .map(move |(state, name)| PreviewState {
                    text: format!("Play {name}"),
                    channel: channel.channel,
                    state: state as u16,
                })
        })
        .collect()
}

/// Every entity of `list` with what `read` makes of its entry.
fn entities<T>(
    answer: &Value,
    list: &str,
    read: impl Fn(&Value) -> serde_json::Result<T>,
) -> Result<Vec<(String, T)>, AnimationInspectorError> {
    answer[list]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| {
            let entity = entry["entity"].as_str().ok_or(AnimationInspectorError::MissingEntity)?;
            let held = read(entry)?;
            Ok((entity.to_owned(), held))
        })
        .collect()
}

fn playback_line(entity: &str, row: &PlaybackRow) -> String {
    let time = row
        .time
        .map_or_else(|| "no time".to_owned(), |time| format!("{time:.2}s"));
    let progress = row.progress.map_or_else(
        || "no progress".to_owned(),
        |progress| format!("{:.0}%", progress * 100.0),
    );
    let contribution = match row.contribution {
        PlaybackContribution::Active => "",
        PlaybackContribution::Outgoing => ", outgoing",
        PlaybackContribution::None => ", not showing",
    };
    format!(
        "{entity} handle {}, owner {}, {}: {time}, {progress}, {:?}, {:?}{contribution}",
        handle_value(row.handle),
        row.owner.value(),
        asset_text(row.asset),
        row.phase,
        row.result,
    )
}

fn transition_line(entity: &str, transition: &TransitionInspection) -> String {
    let interrupted = if transition.interrupted { ", cut in" } else { "" };
    let frozen = if transition.from_frozen_pose {
        ", from a held pose"
    } else {
        ""
    };
    format!(
        "{entity} channel {}: {} to {} {:.0}%{interrupted}{frozen}",
        transition.channel,
        transition.from,
        transition.to,
        transition.progress * 100.0,
    )
}

fn parameter_text(value: &acacia_value::Value) -> String {
    match value {
        acacia_value::Value::Float(value) => format!("{value:.2}"),
        acacia_value::Value::Bool(value) => value.to_string(),
        acacia_value::Value::Int(value) => value.to_string(),
        acacia_value::Value::Vec3(value) => format!("{:.2}, {:.2}, {:.2}", value.x, value.y, value.z),
        other => other.shape().as_str().to_owned(),
    }
}

fn asset_text(asset: Option<AssetId>) -> String {
    asset.map_or_else(|| "no asset".to_owned(), |asset| short(&asset.to_string()))
}

/// Enough of an id to tell two apart on a line.
pub(crate) fn short(id: &str) -> String {
    id.chars().take(8).collect()
}

fn refusal(answer: &Value) -> String {
    answer["detail"]
        .as_str()
        .unwrap_or("The editor cannot answer.")
        .to_owned()
}
