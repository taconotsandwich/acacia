//! What a running Play session tells the editor about its brains: every VM's own account of itself
//! as inspection records, and the commands the panel sends back. The provider registers with the
//! slice when the behavior package is in this image.

use acacia_behavior::inspection::{
    BEHAVIOR_INSPECTION_DOMAIN, BehaviorCommand, identified_records,
};
use acacia_behavior::{BehaviorInstance, BehaviorInstanceId, BehaviorRuntimeSet, GraphSource};
use acacia_ecs::World;
use acacia_editor_play::{GraphRevision, InspectionIdentity, InspectionRecord};
use uuid::Uuid;

use acacia_editor_runtime::inspection::InspectionProvider;

const LINKED_PROVIDER: fn() -> Box<dyn InspectionProvider> = linked_provider;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(acacia_editor_runtime::InspectionProviderFactory(
        LINKED_PROVIDER,
    ));
}

fn linked_provider() -> Box<dyn InspectionProvider> {
    Box::new(BehaviorInspectionProvider)
}

struct BehaviorInspectionProvider;

impl InspectionProvider for BehaviorInspectionProvider {
    fn domain(&self) -> &str {
        BEHAVIOR_INSPECTION_DOMAIN
    }

    fn capture(&self, world: &World, _query: &[u8]) -> Result<Vec<InspectionRecord>, String> {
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

    fn command(&self, world: &mut World, command: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let BehaviorCommand::ForceCondition {
            entity,
            instance,
            revision,
            leaf,
            value,
        } = serde_json::from_slice(command)
            .map_err(|error| format!("not a behavior command: {error}"))?;
        let id: Uuid = entity
            .parse()
            .map_err(|error| format!("entity '{entity}' is not an id: {error}"))?;
        let target = world
            .lookup_by_id(id)
            .ok_or_else(|| format!("no entity {id} in this session"))?;
        let brains = world
            .get_component_mut::<BehaviorRuntimeSet>(target)
            .ok_or_else(|| format!("entity {id} has no brain"))?;
        let instance = BehaviorInstanceId::from_bits(instance);
        let brain = brains
            .get_mut(instance)
            .ok_or_else(|| format!("entity {id} no longer has that brain"))?;
        let running = brain.vm().graph().source().map(GraphSource::revision);
        if running != revision {
            return Err(format!(
                "the brain runs revision {running:?} of its graph, not {revision:?}"
            ));
        }
        brain
            .vm_mut()
            .force_condition(leaf, value)
            .map_err(|error| error.to_string())?;
        brain_records(id, instance, brain)
    }
}

fn brain_records(
    entity: Uuid,
    instance: BehaviorInstanceId,
    brain: &BehaviorInstance,
) -> Result<Vec<InspectionRecord>, String> {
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
                payload: serde_json::to_vec(&identified.record)
                    .map_err(|error| error.to_string())?,
            })
        })
        .collect()
}
