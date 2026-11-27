use crate::pose_preview::{ANIMATION_GRAPH_DOMAIN_KEY, PoseGraphPreviewView};
use crate::session::PosePreviewing;
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_graph_editor::session::GraphEditing;
#[cfg(feature = "graph")]
use acacia_graph_editor::snapshot::GraphSnapshot;
use acacia_ui::script::{UiActionEvent, UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{UiDocumentInstanceId, UiEventId, UiEventPhase};

use super::pose_layers::{Drafts, PoseLayers};
use acacia_editor_ui::presentation::{flag, text};

/// How often a running preview evaluates, in seconds. A pose is a viewport reload,
/// so this stays well under a display's rate.
const TICK: f64 = 1.0 / 30.0;

#[derive(Clone, Default)]
pub(super) struct PosePreview {
    /// When the running preview last evaluated.
    ticked: Option<f64>,
    running: bool,
    parameters: Drafts,
    layers: PoseLayers,
}

impl PosePreview {
    pub(super) fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        collections: &mut UiCollectionRows,
    ) {
        self.parameters.publish(commands);
        let view = snapshot.extensions.get::<PoseGraphPreviewView>();
        let authored = snapshot
            .graph_panel()
            .graph_editor
            .as_ref()
            .is_some_and(|graph| graph.document.domain.key.as_str() == ANIMATION_GRAPH_DOMAIN_KEY);
        self.running = view.is_some();
        for (key, value) in [
            ("pose-preview-offered", authored || view.is_some()),
            ("pose-preview-closed", view.is_none()),
            ("pose-preview-running", view.is_some()),
        ] {
            flag(commands, document, key, value);
        }
        text(
            commands,
            document,
            "pose-preview-status",
            view.map_or("", |view| view.status.as_str()),
        );
        let rows = view
            .into_iter()
            .flat_map(|view| &view.channels)
            .flat_map(|channel| {
                channel.states.iter().map(move |state| {
                    let shown = if channel.shown == Some(state.index) {
                        " (showing)"
                    } else {
                        ""
                    };
                    let tags = if state.tags.is_empty() {
                        String::new()
                    } else {
                        format!(" [{}]", state.tags.join(", "))
                    };
                    UiCollectionRow::new(format!("{}:{}", channel.id, state.index))
                        .text("label", format!("{}{tags}{shown}", state.name))
                        .flag("can-follow", channel.can_follow)
                        .flag("can-reveal", state.source_node.is_some())
                })
            })
            .collect();
        collections.publish(commands, document, "pose-preview-states", rows);
        let parameters = view
            .into_iter()
            .flat_map(|view| &view.parameters)
            .map(|parameter| {
                UiCollectionRow::new(parameter.name.clone())
                    .text("label", format!("{} ({})", parameter.name, parameter.kind))
                    .text("value", parameter.value.clone())
            })
            .collect();
        collections.publish(commands, document, "pose-preview-parameters", parameters);
        self.layers
            .publish(commands, document, snapshot, collections);
    }

    pub(super) fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if let Some(result) = self.layers.handle(event, session) {
            return Some(result);
        }
        let id = event.authored_id().to_string();
        if id == "pose-preview-parameter" {
            let name = event.item_text_key()?.to_string();
            let row = name.clone();
            return self.parameters.follow(
                event,
                session,
                move |snapshot| {
                    let view = snapshot.extensions.get::<PoseGraphPreviewView>()?;
                    let parameter = view.parameters.iter().find(|held| held.name == row)?;
                    Some(parameter.value.clone())
                },
                move |session, value| session.set_pose_parameter(&name, &value),
            );
        }
        if !id.starts_with("pose-preview-")
            || event.what() != (UiEventId::Command, UiEventPhase::End)
        {
            return None;
        }
        let row = event.item_text_key().and_then(state_of_row);
        let result = session.command(move |session| match (id.as_str(), row) {
            ("pose-preview-open", _) => {
                let Some(graph) = session.graphs().graph_snapshot() else {
                    return no_graph();
                };
                session.open_pose_preview(graph.asset_id)
            }
            ("pose-preview-close", _) => session.close_pose_preview(),
            ("pose-preview-play", Some((channel, state))) => {
                session.play_pose_state(channel, state)
            }
            ("pose-preview-then", Some((channel, state))) => {
                session.then_pose_state(channel, state)
            }
            ("pose-preview-reveal", Some((channel, state))) => reveal(session, channel, state),
            _ => no_graph(),
        })?;
        session.with_services(|services| services.render().request_asset_preview(3));
        Some(acacia_editor_ui::actions::result(result))
    }

    /// Move a running preview on. It evaluates only while its panel can be seen.
    pub(super) fn advance(&mut self, now: f64, visible: bool, session: &SessionHandle) {
        if !visible || !self.running {
            self.ticked = None;
            return;
        }
        let Some(ticked) = self.ticked else {
            self.ticked = Some(now);
            return;
        };
        let seconds = now - ticked;
        if seconds < TICK {
            return;
        }
        self.ticked = Some(now);
        if session
            .with_session(move |session| session.advance_pose_preview(seconds as f32))
            .is_some()
        {
            session.with_services(|services| services.render().request_asset_preview(1));
        }
    }

    pub(super) fn next_expiry(&self, now: f64) -> Option<f64> {
        let ticked = self.ticked?;
        Some((ticked + TICK - now).max(0.0))
    }
}

fn state_of_row(key: &str) -> Option<(u32, u16)> {
    let (channel, state) = key.split_once(':')?;
    Some((channel.parse().ok()?, state.parse().ok()?))
}

/// Select the authored node a state shows, in the graph on the canvas.
fn reveal(
    session: &mut acacia_editor::session::EditorSession,
    channel: u32,
    state: u16,
) -> acacia_editor::session::EditorCommandResult {
    let source = session.pose_preview_snapshot().and_then(|view| {
        view.channels
            .into_iter()
            .find(|entry| entry.id == channel)?
            .states
            .into_iter()
            .find(|entry| entry.index == state)?
            .source_node
    });
    match source {
        Some(source) => {
            session
                .graphs_mut()
                .select_graph_element_by_id("node", &source.to_string(), false)
        }
        None => no_graph(),
    }
}

fn no_graph() -> acacia_editor::session::EditorCommandResult {
    acacia_editor::session::EditorCommandResult::failed(
        "Open an animation graph to preview it.",
        "animation",
        acacia_editor::session::EditorCommandErrorKind::Validation,
        vec![acacia_editor::session::EditorRefreshHint::Inspector],
    )
}
