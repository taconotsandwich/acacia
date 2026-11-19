//! What a running brain tells the editor: the records the provider in the play session writes and
//! the panel in the editor reads, and the commands that travel the other way. Both sides link this
//! crate, so neither holds a copy of the format.

use serde::{Deserialize, Serialize};

use crate::{BehaviorHistoryEvent, BehaviorInspection, SourceRevision};

pub const BEHAVIOR_INSPECTION_DOMAIN: &str = "acacia.behavior";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ConditionRecord {
    pub leaf: u32,
    pub name: String,
    pub forced: Option<bool>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BehaviorRecord {
    Brain {
        instance: u64,
        status: String,
        phase: String,
        paused: bool,
        conditions: Vec<ConditionRecord>,
    },
    State {
        instance: u64,
        region: String,
        state: String,
    },
    Task {
        instance: u64,
        region: String,
        path: String,
        leaf: String,
    },
    Node {
        instance: u64,
        region: String,
        path: String,
        node_kind: String,
        status: String,
    },
    History {
        instance: u64,
        sequence: u64,
        event: String,
        detail: String,
        status: Option<String>,
        cause: Option<String>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BehaviorCommand {
    /// Answer a condition from here, or hand it back with `value: null`. Refused unless the brain
    /// still runs `revision` of the graph, since a leaf index means nothing in any other.
    ForceCondition {
        entity: String,
        instance: u64,
        revision: Option<u64>,
        leaf: u32,
        value: Option<bool>,
    },
}

/// A record and the identities a panel uses to find what it came from.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IdentifiedRecord {
    pub graph: Option<SourceRevision>,
    pub execution: Option<u64>,
    pub source: Option<u128>,
    pub record: BehaviorRecord,
}

/// `instance` is the brain's id within its entity, as bits.
pub fn identified_records(instance: u64, inspection: &BehaviorInspection) -> Vec<IdentifiedRecord> {
    let current = inspection.source;
    let mut records = vec![IdentifiedRecord {
        graph: current,
        execution: None,
        source: None,
        record: BehaviorRecord::Brain {
            instance,
            status: format!("{:?}", inspection.status),
            phase: format!("{:?}", inspection.phase),
            paused: inspection.paused,
            conditions: inspection
                .conditions
                .iter()
                .map(|condition| ConditionRecord {
                    leaf: condition.leaf,
                    name: condition.name.clone(),
                    forced: condition.forced,
                })
                .collect(),
        },
    }];
    records.extend(inspection.states.iter().map(|state| IdentifiedRecord {
        graph: current,
        execution: state.execution.map(|execution| execution.to_bits()),
        source: state.source,
        record: BehaviorRecord::State {
            instance,
            region: state.region.clone(),
            state: state.state.clone(),
        },
    }));
    records.extend(inspection.tasks.iter().map(|task| IdentifiedRecord {
        graph: current,
        execution: Some(task.execution.to_bits()),
        source: task.source,
        record: BehaviorRecord::Task {
            instance,
            region: task.region.clone(),
            path: task.path.clone(),
            leaf: task.leaf.clone(),
        },
    }));
    records.extend(inspection.nodes.iter().map(|node| IdentifiedRecord {
        graph: current,
        execution: None,
        source: node.source,
        record: BehaviorRecord::Node {
            instance,
            region: node.region.clone(),
            path: node.path.clone(),
            node_kind: format!("{:?}", node.kind),
            status: format!("{:?}", node.status),
        },
    }));
    records.extend(inspection.history.iter().map(|entry| {
        let (event, detail, status, cause) = describe(&entry.event);
        IdentifiedRecord {
            graph: entry.graph,
            execution: entry.execution.map(|execution| execution.to_bits()),
            source: entry.source,
            record: BehaviorRecord::History {
                instance,
                sequence: entry.sequence,
                event: event.to_owned(),
                detail,
                status,
                cause,
            },
        }
    }));
    records
}

fn describe(
    event: &BehaviorHistoryEvent,
) -> (&'static str, String, Option<String>, Option<String>) {
    match event {
        BehaviorHistoryEvent::TaskStarted { region, leaf } => {
            ("task_started", format!("{region}: {leaf}"), None, None)
        }
        BehaviorHistoryEvent::TaskExited {
            region,
            leaf,
            status,
            cause,
        } => (
            "task_exited",
            format!("{region}: {leaf}"),
            Some(format!("{status:?}")),
            Some(format!("{cause:?}")),
        ),
        BehaviorHistoryEvent::Transition {
            region,
            from,
            to,
            forced,
        } => (
            if *forced {
                "forced_transition"
            } else {
                "transition"
            },
            format!("{region}: {} -> {to}", from.as_deref().unwrap_or("(none)")),
            None,
            None,
        ),
        BehaviorHistoryEvent::RootCompleted(status) => (
            "root_completed",
            String::new(),
            Some(format!("{status:?}")),
            None,
        ),
        BehaviorHistoryEvent::Finished(status) => {
            ("finished", String::new(), Some(format!("{status:?}")), None)
        }
        BehaviorHistoryEvent::Stopped(cause) => {
            ("stopped", String::new(), None, Some(format!("{cause:?}")))
        }
        BehaviorHistoryEvent::Reset => ("reset", String::new(), None, None),
        BehaviorHistoryEvent::Replaced => ("replaced", String::new(), None, None),
    }
}
