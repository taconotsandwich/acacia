//! Live runtime state tracking and toolbar debug-target picker for the Graph
//! panel. Captures at most once per editor frame, only while Play or remote
//! inspection runs, the Graph panel is visible, and the open graph's domain
//! has a registered [`crate::GraphLiveAdapter`].

use acacia_editor_host::session_thread::SessionHandle;
use acacia_editor_ui::{
    actions::ShellActionError,
    elements::Elements,
    presentation::{flag, text},
};
use acacia_ui_api::{UIDocumentInstanceId, UIEventId, UIEventPhase};
use acacia_ui_script::{UIActionEvent, UICollectionRow, UICollectionRows, UIPresentationCommands};

use crate::live::{GraphLiveState, STALE_GRAPH_MESSAGE, has_live_adapter};
use crate::session::GraphEditing;
use crate::snapshot::GraphSnapshot;

const AUTO_KEY: &str = "auto";
const POPUP_ID: &str = "graph-debug-target-popup";
const BUTTON_ID: &str = "graph-debug-target";
const OPTION_ID: &str = "graph-debug-target-option";
const REMOTE_POLL_INTERVAL: f64 = 0.1;

#[derive(Clone, Default)]
pub(super) struct Live {
    visible: bool,
    eligible: bool,
    remote_only: bool,
    next_remote_poll: f64,
    last_session_version: u64,
    pending_capture: bool,
    state: GraphLiveState,
    picker_open: bool,
    picker_shown: bool,
}

impl Live {
    pub fn is_active(&self) -> bool {
        self.state.active
    }

    pub fn is_stale(&self) -> bool {
        self.state.active && self.state.stale
    }

    pub fn state(&self) -> &GraphLiveState {
        &self.state
    }

    pub fn next_expiry(&self, now: f64) -> Option<f64> {
        (self.eligible && self.remote_only).then(|| (self.next_remote_poll - now).max(0.0))
    }

    pub fn observe(&mut self, visible: bool, session: &SessionHandle, now: f64) -> bool {
        self.visible = visible;
        let snapshot = session.read();
        let graph_panel = snapshot.snapshot.graph_panel();
        let eligible = visible
            && graph_panel.live_inspection_active
            && graph_panel
                .graph_editor
                .as_ref()
                .is_some_and(|graph| has_live_adapter(graph.document.domain.key.as_str()));

        if eligible {
            let became_eligible = !self.eligible;
            let version = session.version();
            let session_advanced = version != self.last_session_version;
            let remote_only = snapshot.snapshot.play_session_state == acacia_editor::play::PlaySessionState::Stopped;
            let remote_due = remote_only && now >= self.next_remote_poll;
            self.eligible = true;
            self.remote_only = remote_only;
            if became_eligible || session_advanced || remote_due {
                self.pending_capture = true;
                self.last_session_version = version;
                if remote_only {
                    self.next_remote_poll = now + REMOTE_POLL_INTERVAL;
                }
                return true;
            }
            return false;
        }
        self.eligible = false;
        self.remote_only = false;
        self.next_remote_poll = 0.0;
        self.last_session_version = 0;
        self.pending_capture = false;
        let was_active = self.state.active || self.picker_open;
        if was_active {
            self.state = GraphLiveState::inactive();
            self.picker_open = false;
        }
        was_active
    }

    pub fn take_capture_request(&mut self) -> bool {
        std::mem::take(&mut self.pending_capture)
    }

    pub fn apply_frame(&mut self, live: Option<GraphLiveState>) {
        if let Some(state) = live {
            if !state.active {
                self.picker_open = false;
            }
            self.state = state;
        }
    }

    pub fn cancel(&mut self) -> bool {
        std::mem::take(&mut self.picker_open)
    }

    pub fn handle(&mut self, event: &UIActionEvent, session: &SessionHandle) -> Option<Result<(), ShellActionError>> {
        if event.authored_id() == POPUP_ID && event.what() == (UIEventId::Popup, UIEventPhase::End) {
            self.picker_open = false;
            return Some(Ok(()));
        }
        if event.what() != (UIEventId::Command, UIEventPhase::End) {
            return None;
        }
        match event.authored_id() {
            BUTTON_ID => {
                if self.state.active {
                    self.picker_open = !self.picker_open;
                } else {
                    self.picker_open = false;
                }
                Some(Ok(()))
            }
            OPTION_ID => {
                let key = event.item_text_key()?.to_owned();
                self.picker_open = false;
                let result = session.command(move |session| {
                    let target = (key != AUTO_KEY).then_some(key.as_str());
                    session.graphs_mut().set_graph_debug_target(target)
                })?;
                if self.visible && self.state.active {
                    self.pending_capture = true;
                    self.last_session_version = session.version();
                }
                Some(acacia_editor_ui::actions::result(result))
            }
            _ => None,
        }
    }

    pub fn publish(
        &mut self,
        commands: &mut UIPresentationCommands,
        document: UIDocumentInstanceId,
        elements: &Elements,
        collections: &mut UICollectionRows,
    ) {
        let active = self.state.active;
        let stale = active && self.state.stale;
        flag(commands, document, "graph-live", active);
        flag(commands, document, "graph-live-stale", stale);

        let live_class = if stale {
            "stale"
        } else if active && self.state.target.is_some() {
            "active"
        } else {
            ""
        };
        text(commands, document, "graph-live-class", live_class);
        text(
            commands,
            document,
            "graph-surface-class",
            if stale { "live-stale" } else { "" },
        );

        let target_label = if !active {
            ""
        } else if let Some(target_id) = self.state.target {
            self.state
                .targets
                .iter()
                .find(|target| target.entity == target_id)
                .map_or("Target", |target| target.label.as_str())
        } else {
            "No running target"
        };
        text(commands, document, "graph-debug-target-label", target_label);

        let stale_text = if stale {
            self.state.diagnostic.as_deref().unwrap_or(STALE_GRAPH_MESSAGE)
        } else {
            ""
        };
        text(commands, document, "graph-live-stale-text", stale_text);

        let tooltip = if stale {
            stale_text
        } else if self.state.pinned_target.is_some() {
            "Pinned debug target (click to switch)"
        } else {
            "Debug target: follows Hierarchy selection or first running entity"
        };
        text(commands, document, "graph-live-tooltip", tooltip);

        let mut rows = Vec::new();
        if active {
            rows.push(
                UICollectionRow::new(AUTO_KEY)
                    .text("label", "Auto (Hierarchy / First)")
                    .text(
                        "class",
                        if self.state.pinned_target.is_none() {
                            "highlighted"
                        } else {
                            ""
                        },
                    )
                    .text(
                        "tone",
                        if self.state.pinned_target.is_none() {
                            "current"
                        } else {
                            ""
                        },
                    ),
            );
            for target in &self.state.targets {
                let is_chosen = self.state.target == Some(target.entity);
                let is_pinned = self.state.pinned_target == Some(target.entity);
                rows.push(
                    UICollectionRow::new(target.entity.to_string())
                        .text("label", &target.label)
                        .text("class", if is_pinned { "highlighted" } else { "" })
                        .text("tone", if is_chosen { "current" } else { "" }),
                );
            }
        }
        collections.publish(commands, document, "graph-debug-targets", rows);

        if !active {
            self.picker_open = false;
        }
        if self.picker_shown != self.picker_open {
            if let Some(popup) = elements.get(POPUP_ID) {
                if self.picker_open {
                    let anchor = elements.get(BUTTON_ID);
                    commands.open_modal(popup, anchor);
                    self.picker_shown = true;
                } else {
                    commands.close_popup(popup);
                    self.picker_shown = false;
                }
            } else if !self.picker_open {
                self.picker_shown = false;
            }
        }
    }
}
