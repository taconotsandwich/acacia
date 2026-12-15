//! What a running brain tells an inspector: the records the provider in the
//! running session writes and the panel reads, and the commands that travel the
//! other way. Both sides link this crate, so neither holds a copy of the format.

use acacia_binary::typed_payload;
use acacia_ecs::World;
use acacia_inspection::{GraphRevision, InspectionIdentity, InspectionProvider, InspectionRecord};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    BehaviorHistoryEvent, BehaviorInspection, BehaviorInstance, BehaviorInstanceId, BehaviorRuntimeSet, GraphSource,
    SourceRevision,
};

pub const BEHAVIOR_INSPECTION_DOMAIN: &str = "acacia.behavior";
/// The type name of an encoded [`BehaviorRecord`].
pub const BEHAVIOR_RECORD_PAYLOAD: &str = "acacia.behavior.inspection.record";
/// The type name of an encoded [`BehaviorCommand`].
pub const BEHAVIOR_COMMAND_PAYLOAD: &str = "acacia.behavior.inspection.command";

/// Runtime inspection provider for [`BehaviorRuntimeSet`] brains.
pub struct BehaviorInspectionProvider;

/// Build a [`BehaviorInspectionProvider`].
pub fn behavior_inspection_provider() -> Box<dyn InspectionProvider> {
    Box::new(BehaviorInspectionProvider)
}

impl InspectionProvider for BehaviorInspectionProvider {
    fn domain(&self) -> &str {
        BEHAVIOR_INSPECTION_DOMAIN
    }

    fn capture(
        &self,
        world: &World,
        _query: &[u8],
    ) -> Result<Vec<InspectionRecord>, acacia_inspection::InspectionProviderError> {
        let mut records = Vec::new();
        for entity in world.entities() {
            let Some(brains) = world.get_component::<BehaviorRuntimeSet>(entity) else {
                continue;
            };
            let Some(id) = world.get_entity_id(entity) else {
                continue;
            };
            for (instance, brain) in brains.iter() {
                records.extend(brain_records(id, instance, brain)?);
            }
        }
        Ok(records)
    }

    fn command(
        &self,
        world: &mut World,
        command: &[u8],
    ) -> Result<Vec<InspectionRecord>, acacia_inspection::InspectionProviderError> {
        use acacia_inspection::InspectionProviderError;
        let BehaviorCommand::ForceCondition {
            entity,
            instance,
            revision,
            leaf,
            value,
        } = typed_payload::decode(BEHAVIOR_COMMAND_PAYLOAD, command)
            .map_err(|error| InspectionProviderError::InvalidCommand(format!("not a behavior command: {error}")))?;
        let id: Uuid = entity.parse().map_err(|error| {
            InspectionProviderError::InvalidCommand(format!("entity '{entity}' is not an id: {error}"))
        })?;
        let target = world
            .lookup_by_id(id)
            .ok_or_else(|| InspectionProviderError::MissingState(format!("no entity {id} in this session")))?;
        let brains = world
            .get_component_mut::<BehaviorRuntimeSet>(target)
            .ok_or_else(|| InspectionProviderError::MissingState(format!("entity {id} has no brain")))?;
        let instance = BehaviorInstanceId::from_bits(instance);
        let brain = brains
            .get_mut(instance)
            .ok_or_else(|| InspectionProviderError::MissingState(format!("entity {id} no longer has that brain")))?;
        let running = brain.vm().graph().source().map(GraphSource::revision);
        if running != revision {
            return Err(InspectionProviderError::Failed(format!(
                "the brain runs revision {running:?} of its graph, not {revision:?}"
            )));
        }
        brain
            .vm_mut()
            .force_condition(leaf, value)
            .map_err(|error| InspectionProviderError::Failed(error.to_string()))?;
        brain_records(id, instance, brain)
    }
}

fn brain_records(
    entity: Uuid,
    instance: BehaviorInstanceId,
    brain: &BehaviorInstance,
) -> Result<Vec<InspectionRecord>, acacia_inspection::InspectionProviderError> {
    identified_records(instance.to_bits(), &brain.vm().inspect())
        .into_iter()
        .map(|identified| {
            Ok(InspectionRecord {
                identity: InspectionIdentity {
                    entity,
                    graph_revision: identified.graph.map(|graph| GraphRevision {
                        graph: Uuid::from_u128(graph.graph),
                        revision: graph.revision,
                    }),
                    execution: identified.execution,
                    source_node: identified.source.map(Uuid::from_u128),
                },
                payload: typed_payload::encode(BEHAVIOR_RECORD_PAYLOAD, &identified.record)?,
            })
        })
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ConditionRecord {
    pub leaf: u32,
    pub name: String,
    pub forced: Option<bool>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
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

fn describe(event: &BehaviorHistoryEvent) -> (&'static str, String, Option<String>, Option<String>) {
    match event {
        BehaviorHistoryEvent::TaskStarted { region, leaf } => ("task_started", format!("{region}: {leaf}"), None, None),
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
            if *forced { "forced_transition" } else { "transition" },
            format!("{region}: {} -> {to}", from.as_deref().unwrap_or("(none)")),
            None,
            None,
        ),
        BehaviorHistoryEvent::RootCompleted(status) => {
            ("root_completed", String::new(), Some(format!("{status:?}")), None)
        }
        BehaviorHistoryEvent::Finished(status) => ("finished", String::new(), Some(format!("{status:?}")), None),
        BehaviorHistoryEvent::Stopped(cause) => ("stopped", String::new(), None, Some(format!("{cause:?}"))),
        BehaviorHistoryEvent::Reset => ("reset", String::new(), None, None),
        BehaviorHistoryEvent::Replaced => ("replaced", String::new(), None, None),
    }
}

#[cfg(test)]
#[path = "tests/inspection.rs"]
mod tests;
