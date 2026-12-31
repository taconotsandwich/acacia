//! What changes in the session between two looks at it, told as events.

use acacia_editor::state::{AssetEntry, EditorPanelSnapshot, Node, Revised};
use acacia_editor_protocol::jobs::events::EventLog;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The session as its events last told it, which the next look is compared to.
#[derive(Debug, Default)]
pub(super) struct Samples {
    /// The publish the events were last told from; none before the first look.
    pub(super) version: u64,
    nodes: Revised<Vec<Arc<Node>>>,
    pub(super) world_revision: u64,
    assets: Revised<Vec<AssetEntry>>,
    pub(super) assets_revision: u64,
    previous: BTreeMap<&'static str, Value>,
}

impl Samples {
    fn changed(&mut self, log: &mut EventLog, topic: &'static str, value: Value) {
        if self.previous.get(topic) != Some(&value) {
            log.push(topic, value.clone());
            self.previous.insert(topic, value);
        }
    }

    /// Tell `log` what `snapshot` changed.
    pub(super) fn take(&mut self, snapshot: &EditorPanelSnapshot, log: &mut EventLog) {
        self.changed(
            log,
            "selection.changed",
            json!({"nodes":snapshot.selected_node_ids,"asset":snapshot.selected_asset_id}),
        );
        if self.nodes != snapshot.nodes {
            self.nodes.clone_from(&snapshot.nodes);
            self.world_revision += 1;
        }
        self.changed(
            log,
            "world.changed",
            json!({
                "project": snapshot.project_path,
                "document": snapshot.world_document_path,
                "revision": self.world_revision,
                "nodeCount": snapshot.nodes.len(),
                "dirty": snapshot.is_world_dirty,
                "undo": snapshot.undo_label,
                "redo": snapshot.redo_label,
            }),
        );
        self.changed(
            log,
            "runtime.changed",
            json!({
                "play": format!("{:?}", snapshot.play_session_state),
                "scripts": format!("{:?}", snapshot.script_reload_state),
            }),
        );
        if self.assets != snapshot.assets {
            self.assets.clone_from(&snapshot.assets);
            self.assets_revision += 1;
        }
        self.changed(
            log,
            "assets.changed",
            json!({"count":snapshot.assets.len(),"revision":self.assets_revision}),
        );
        self.changed(
            log,
            "jobs.changed",
            json!(
                snapshot
                    .run_jobs
                    .iter()
                    .map(|job| {
                        let mut item = json!({
                            "id": job.id,
                            "status": format!("{:?}", job.status),
                            "label": job.label,
                            "progressPercent": job.progress_percent,
                            "message": job.message,
                            "queuedAtMs": job.queued_at_ms,
                        });
                        if let Some(started_at_ms) = job.started_at_ms {
                            item["startedAtMs"] = json!(started_at_ms);
                        }
                        if let Some(duration_ms) = job.duration_ms {
                            item["durationMs"] = json!(duration_ms);
                        }
                        item
                    })
                    .collect::<Vec<_>>()
            ),
        );
        let entries: Vec<_> = snapshot
            .console_entries
            .iter()
            .rev()
            .take(32)
            .rev()
            .map(|entry| json!({"level":entry.level.label(),"message":entry.message,"source":entry.source}))
            .collect();
        let total = snapshot.console_entries.len();
        self.changed(
            log,
            "console.changed",
            json!({"entries":entries,"total":total,"truncated":total>32}),
        );
    }
}
