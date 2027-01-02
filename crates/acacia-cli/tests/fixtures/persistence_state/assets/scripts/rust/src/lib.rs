use std::{
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use acacia::persistence::SaveMetadata;
use acacia::script::{script, serializable, ScriptCtx, Start, Update};
use serde_json::{json, Value};

#[serializable]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct SaveState {
    level: String,
    score: i64,
    health: i64,
    inventory: Vec<String>,
}

impl SaveState {
    fn reviewed_semantic() -> Self {
        Self {
            level: "forest-temple".to_string(),
            score: 4200,
            health: 87,
            inventory: vec![
                "bronze-key".to_string(),
                "healing-herb".to_string(),
                "moon-shard".to_string(),
            ],
        }
    }

    fn sentinel() -> Self {
        Self {
            level: "sentinel-level".to_string(),
            score: -11,
            health: 1,
            inventory: vec!["sentinel-item".to_string()],
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "level": self.level,
            "score": self.score,
            "health": self.health,
            "inventory": self.inventory,
        })
    }
}

#[script]
#[derive(Clone, Default)]
struct SaveProbe {
    control_dir: PathBuf,
    live: SaveState,
    last_seq: u64,
    ready: bool,
}

impl Start for SaveProbe {
    fn start(&mut self, _cx: &mut ScriptCtx) {
        let dir = PathBuf::from(
            std::env::var_os("ACACIA_PERSISTENCE_CONTROL_DIR")
                .expect("ACACIA_PERSISTENCE_CONTROL_DIR must name the control directory"),
        );
        self.control_dir = dir;
        let mode = fs::read_to_string(self.control_dir.join("mode.txt"))
            .expect("mode.txt should select initial live state")
            .trim()
            .to_string();
        self.live = match mode.as_str() {
            "semantic" => SaveState::reviewed_semantic(),
            "sentinel" => SaveState::sentinel(),
            other => panic!("unexpected persistence probe mode: {other}"),
        };
        self.publish_state("ready", None, None);
        self.ready = true;
    }
}

impl Update for SaveProbe {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if !self.ready {
            return;
        }
        let command_path = self.control_dir.join("command.json");
        let Ok(raw) = fs::read_to_string(&command_path) else {
            return;
        };
        let command: Value = serde_json::from_str(&raw).expect("command.json must contain valid JSON");
        let seq = command["seq"].as_u64().expect("command.seq must be a u64");
        if seq <= self.last_seq {
            return;
        }
        self.last_seq = seq;

        let op = command["op"].as_str().expect("command.op must be a string");
        let slot = command["slot"].as_str().unwrap_or("slot_0").to_owned();
        let mut slots = None;
        let outcome = match op {
            "save" => {
                let mut metadata = SaveMetadata::default();
                if let Some(map) = command["metadata"].as_object() {
                    for (key, value) in map {
                        let value = value.as_str().expect("metadata values must be strings");
                        metadata = metadata.with_custom(key, value);
                    }
                }
                match cx.save_system().write(&slot, &mut self.live, Some(&metadata)) {
                    Ok(()) => {
                        let listed = cx.save_system().list_slots().expect("list saves after save");
                        slots = Some(
                            listed
                                .into_iter()
                                .map(|entry| {
                                    json!({
                                        "name": entry.name,
                                        "data_version": entry.data_version,
                                        "timestamp_unix_seconds": entry
                                            .timestamp
                                            .duration_since(UNIX_EPOCH)
                                            .expect("a save written after 1970")
                                            .as_secs(),
                                        "metadata": entry.custom_metadata,
                                    })
                                })
                                .collect::<Vec<_>>(),
                        );
                        "saved".to_string()
                    }
                    Err(err) => format!("error: {err}"),
                }
            }
            "load" => match cx.save_system().read::<SaveState>(&slot) {
                Ok(Some(save)) => {
                    self.live = save.data;
                    "loaded".to_string()
                }
                Ok(None) => "empty".to_string(),
                Err(err) => format!("error: {err}"),
            },
            "snapshot" => "snapshot".to_string(),
            other => format!("error: unknown op {other}"),
        };
        self.publish_state("command", Some(outcome), slots);
    }
}

impl SaveProbe {
    fn publish_state(&self, phase: &str, outcome: Option<String>, slots: Option<Vec<Value>>) {
        let report = json!({
            "phase": phase,
            "seq": self.last_seq,
            "outcome": outcome,
            "live_state": self.live.to_json(),
            "slots": slots,
        });
        let encoded = serde_json::to_string(&report).expect("encode SaveProbe report");
        println!("SAVE_PROBE_STATE {encoded}");
        let _ = io::stdout().flush();
        write_atomic(&self.control_dir.join("state.json"), encoded.as_bytes());
    }
}

fn write_atomic(destination: &Path, bytes: &[u8]) {
    let tmp = destination.with_extension("tmp");
    fs::write(&tmp, bytes).unwrap_or_else(|error| panic!("write {}: {error}", tmp.display()));
    fs::rename(&tmp, destination).unwrap_or_else(|error| panic!("rename {}: {error}", destination.display()));
}
