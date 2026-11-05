use acacia_editor_protocol::agentic::ObserveArguments;
use acacia_scripting_tools::AgenticError;
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};

#[derive(Debug)]
pub(crate) struct Events {
    id: String,
    sequence: u64,
    nodes: Vec<acacia_editor::state::Node>,
    world_revision: u64,
    assets: Vec<acacia_editor::state::AssetEntry>,
    assets_revision: u64,
    events: VecDeque<Value>,
    previous: BTreeMap<&'static str, Value>,
}

impl Default for Events {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            sequence: 0,
            nodes: Vec::new(),
            world_revision: 0,
            assets: Vec::new(),
            assets_revision: 0,
            events: VecDeque::new(),
            previous: BTreeMap::new(),
        }
    }
}

impl Events {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn world_revision(&self) -> u64 {
        self.world_revision
    }

    pub fn assets_revision(&self) -> u64 {
        self.assets_revision
    }

    pub fn push(&mut self, topic: &str, mut data: Value) {
        let encoded = data.to_string();
        if encoded.len() > 8 * 1024 {
            data = json!({"truncated":true,"originalBytes":encoded.len(),"preview":&encoded[..encoded.floor_char_boundary(1024)]});
        }
        self.sequence += 1;
        self.events
            .push_back(json!({"sequence":self.sequence,"topic":topic,"data":data}));
        if self.events.len() > 128 {
            self.events.pop_front();
        }
    }

    fn changed(&mut self, topic: &'static str, value: Value) {
        if self.previous.get(topic) != Some(&value) {
            self.push(topic, value.clone());
            self.previous.insert(topic, value);
        }
    }

    pub fn sample(&mut self, snapshot: &acacia_editor::state::EditorPanelSnapshot) {
        self.changed(
            "selection.changed",
            json!({"nodes":snapshot.selected_node_ids,"asset":snapshot.selected_asset_id}),
        );
        if self.nodes != snapshot.nodes {
            self.nodes.clone_from(&snapshot.nodes);
            self.world_revision += 1;
        }
        self.changed("world.changed", json!({"project":snapshot.project_path,"document":snapshot.world_document_path,"revision":self.world_revision,"nodeCount":snapshot.nodes.len(),"dirty":snapshot.is_world_dirty,"undo":snapshot.undo_label,"redo":snapshot.redo_label}));
        self.changed(
            "runtime.changed",
            json!({"play":format!("{:?}",snapshot.play_session_state),"scripts":format!("{:?}",snapshot.script_reload_state)}),
        );
        if self.assets != snapshot.assets {
            self.assets.clone_from(&snapshot.assets);
            self.assets_revision += 1;
        }
        self.changed(
            "assets.changed",
            json!({"count":snapshot.assets.len(),"revision":self.assets_revision}),
        );
        self.changed("jobs.changed", json!(snapshot.jobs.iter().map(|job| json!({"id":job.id.as_u64(),"kind":format!("{:?}",job.kind),"status":format!("{:?}",job.status),"label":job.label,"progressPercent":job.progress_percent,"message":job.message})).collect::<Vec<_>>()));
        let entries: Vec<_> = snapshot.console_entries.iter().rev().take(32).rev().map(|entry| json!({"level":entry.level.label(),"message":entry.message,"source":entry.source})).collect();
        self.changed("console.changed", json!({"entries":entries,"total":snapshot.console_entries.len(),"truncated":snapshot.console_entries.len()>32}));
    }

    pub fn observe(&self, args: ObserveArguments) -> Result<Value, AgenticError> {
        let limit = args.limit.unwrap_or(64);
        if !(1..=128).contains(&limit) || args.wait_ms.unwrap_or(0) > 30_000 {
            return Err(AgenticError::new(
                "invalid_arguments",
                "limit must be 1–128 and waitMs at most 30000",
            ));
        }
        let cursor = match args.cursor {
            None => 0,
            Some(cursor) => {
                let (id, sequence) = cursor.rsplit_once(':').ok_or_else(|| {
                    AgenticError::new("invalid_cursor", "Use a cursor returned by this session")
                })?;
                if id != self.id {
                    return Err(AgenticError::new(
                        "session_changed",
                        "The cursor belongs to another session; start observing without a cursor",
                    ));
                }
                sequence
                    .parse::<u64>()
                    .ok()
                    .filter(|value| *value <= self.sequence)
                    .ok_or_else(|| {
                        AgenticError::new(
                            "invalid_cursor",
                            "Cursor is beyond the current event sequence",
                        )
                    })?
            }
        };
        let oldest = self
            .events
            .front()
            .and_then(|value| value["sequence"].as_u64())
            .unwrap_or(self.sequence + 1);
        let mut next = cursor;
        let mut page = Vec::new();
        for event in self.events.iter().filter(|event| {
            event["sequence"]
                .as_u64()
                .is_some_and(|sequence| sequence > cursor)
        }) {
            next = event["sequence"].as_u64().unwrap_or(next);
            if args.topic.as_ref().is_none_or(|topic| {
                event["topic"]
                    .as_str()
                    .is_some_and(|name| name == topic || topic == "*")
            }) {
                page.push(event);
                if page.len() == limit {
                    break;
                }
            }
        }
        Ok(
            json!({"events":page,"cursor":format!("{}:{next}", self.id),"gap":cursor.saturating_add(1)<oldest,"oldestSequence":oldest,"hasMore":next<self.sequence}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cursor_reports_eviction_filters_without_stalling_and_rejects_other_sessions() {
        let mut events = Events::default();
        let cursor = events.observe(ObserveArguments::default()).unwrap()["cursor"]
            .as_str()
            .unwrap()
            .to_string();
        for i in 0..140 {
            events.push("jobs.changed", json!(i));
        }
        let page = events
            .observe(ObserveArguments {
                cursor: Some(cursor),
                topic: Some("console.changed".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(page["gap"], true);
        assert_eq!(page["hasMore"], false);
        assert_eq!(page["events"], json!([]));
        assert!(Events::default()
            .observe(ObserveArguments {
                cursor: page["cursor"].as_str().map(str::to_owned),
                ..Default::default()
            })
            .is_err());
    }
}
