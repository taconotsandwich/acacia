use super::ecs_ir_wire::{EcsIrInputAck, EcsIrScriptKey, EcsIrSnapshotBatch};
use super::{
    EcsIrReplicationStatus, ReplicationBridgeRole, ReplicationBridgeSession, network_identity,
};
use crate::core::net::ConnectionId;
use crate::prediction::InputSeq;
use acacia_core::{Entity, Resource};
use acacia_ecs::World;
use std::collections::{BTreeMap, BTreeSet};

/// A processed input confirmed by the script state applied in the same batch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NetworkInputAck {
    pub snapshot_sequence: u64,
    pub sequence: InputSeq,
    pub server_tick: u64,
}

#[derive(Clone, Copy)]
pub(crate) struct AcceptedInput {
    pub entity: Entity,
    pub attachment: u64,
    pub generation: u64,
    pub owner: ConnectionId,
    pub sequence: InputSeq,
}

#[derive(Clone, Copy)]
struct AppliedInput {
    attachment: (Entity, u64),
    generation: u64,
    snapshot_sequence: u64,
    server_tick: u64,
    ack: EcsIrInputAck,
}

/// Shared input progress for the two script hosts.
#[derive(Default)]
pub struct ScriptInputProgress {
    pub(crate) server: BTreeMap<EcsIrScriptKey, AcceptedInput>,
    client: BTreeMap<(u64, EcsIrScriptKey), AppliedInput>,
}

impl Resource for ScriptInputProgress {}

impl ScriptInputProgress {
    pub(crate) fn clear_entity(&mut self, entity: Entity) {
        self.server.retain(|_, input| input.entity != entity);
    }

    pub(crate) fn clear_peer(&mut self, peer: ConnectionId) {
        self.client.retain(|(source, _), _| *source != peer.0);
        self.server.retain(|_, input| input.owner != peer);
    }

    pub(crate) fn clear(&mut self) {
        self.client.clear();
        self.server.clear();
    }

    pub(crate) fn publish(
        &mut self,
        world: &World,
        generation: u64,
        peer: ConnectionId,
        batch: &EcsIrSnapshotBatch,
    ) {
        let replaced = batch
            .scripts()
            .iter()
            .map(|bytes| {
                let snapshot = super::script::decode_script_snapshot(bytes)
                    .expect("published script snapshot was validated");
                EcsIrScriptKey::new(snapshot.entity(), snapshot.script_type_id())
                    .expect("published script identity was validated")
            })
            .collect::<BTreeSet<_>>();
        self.client.retain(|(source, key), input| {
            *source != peer.0
                || (!replaced.contains(key)
                    && input.generation == generation
                    && batch.despawns().binary_search(&key.entity()).is_err()
                    && batch.removed_scripts().binary_search(key).is_err()
                    && batch.owners().iter().all(|owner| {
                        owner.entity() != key.entity() || owner.owner() == Some(input.ack.owner())
                    }))
        });
        for ack in batch.input_acks() {
            let attachment = world
                .get_resource::<super::NetworkEntityMappings>()
                .and_then(|mappings| {
                    mappings
                        .resolve_inbound(peer, ack.key().entity())
                        .ok()
                        .flatten()
                })
                .and_then(|entity| {
                    crate::rpc::dispatch::attachment_identity(
                        world,
                        entity,
                        ack.key().script_type_id(),
                    )
                    .map(|attachment| (entity, attachment))
                });
            let Some(attachment) = attachment else {
                continue;
            };
            self.client.insert(
                (peer.0, ack.key()),
                AppliedInput {
                    attachment,
                    generation,
                    snapshot_sequence: batch.sequence().get(),
                    server_tick: batch.time().tick,
                    ack: *ack,
                },
            );
        }
    }

    pub(crate) fn read(
        &self,
        bridge: &ReplicationBridgeSession,
        status: &EcsIrReplicationStatus,
        identity: super::NetworkIdentity,
        script_type: u64,
        attachment: Option<(Entity, u64)>,
    ) -> Option<NetworkInputAck> {
        if bridge.status().role != ReplicationBridgeRole::Client {
            return None;
        }
        let key = EcsIrScriptKey::new(identity.network_id, script_type).ok()?;
        self.client.iter().find_map(|((peer, candidate), input)| {
            (*candidate == key
                && attachment == Some(input.attachment)
                && input.generation == bridge.status().generation
                && identity.owner == Some(input.ack.owner())
                && status.current_peer_ready(bridge, ConnectionId(*peer)))
            .then_some(NetworkInputAck {
                snapshot_sequence: input.snapshot_sequence,
                sequence: input.ack.sequence(),
                server_tick: input.server_tick,
            })
        })
    }
}

pub fn network_input_ack(
    world: &World,
    entity: Entity,
    script_type: u64,
) -> Option<NetworkInputAck> {
    world.get_resource::<ScriptInputProgress>()?.read(
        world
            .get_resource::<ReplicationBridgeSession>()
            .as_deref()?,
        world.get_resource::<EcsIrReplicationStatus>().as_deref()?,
        network_identity(world, entity)?,
        script_type,
        crate::rpc::dispatch::attachment_identity(world, entity, script_type)
            .map(|attachment| (entity, attachment)),
    )
}

pub(crate) fn synchronize_server(world: &mut World, bridge: &ReplicationBridgeSession) {
    let Some(mut progress) = world.remove_resource::<ScriptInputProgress>() else {
        return;
    };
    let session = bridge.status();
    let peers = bridge.peers();
    progress.server.retain(|key, input| {
        input.generation == session.generation
            && matches!(
                session.role,
                ReplicationBridgeRole::Server | ReplicationBridgeRole::Host
            )
            && peers.contains(&input.owner)
            && network_identity(world, input.entity).is_some_and(|identity| {
                identity.network_id == key.entity() && identity.owner == Some(input.owner)
            })
            && crate::rpc::dispatch::attachment_identity(world, input.entity, key.script_type_id())
                == Some(input.attachment)
    });
    world.insert_resource(progress);
}

pub(crate) fn server_ack(
    world: &World,
    key: EcsIrScriptKey,
    peer: ConnectionId,
) -> Option<EcsIrInputAck> {
    let progress = world.get_resource::<ScriptInputProgress>()?;
    let input = progress.server.get(&key)?;
    if input.owner != peer {
        return None;
    }
    EcsIrInputAck::new(key, peer, input.sequence).ok()
}

pub(crate) fn validate_client(
    world: &World,
    peer: ConnectionId,
    catalog: &super::ScriptReplicationCatalog,
    batch: &EcsIrSnapshotBatch,
) -> Result<(), super::EcsIrClientApplyError> {
    let mut field_counts = BTreeMap::new();
    for bytes in batch.scripts() {
        let snapshot = super::script::decode_script_snapshot(bytes)?;
        if catalog
            .record(snapshot.script_type_id())
            .is_some_and(|record| {
                record
                    .fields()
                    .iter()
                    .any(|field| field.policy().predict || field.policy().interpolate)
                    && record.fields().len() != snapshot.fields().len()
            })
        {
            return Err(super::EcsIrClientApplyError::CommitInvariant(
                "predicted or interpolated scripts require complete authoritative state",
            ));
        }
        field_counts.insert(
            (snapshot.entity(), snapshot.script_type_id()),
            snapshot.fields().len(),
        );
    }
    for ack in batch.input_acks() {
        let owner = batch
            .owners()
            .iter()
            .find(|owner| owner.entity() == ack.key().entity())
            .map(|owner| owner.owner())
            .unwrap_or_else(|| {
                let entity = world
                    .get_resource::<super::NetworkEntityMappings>()?
                    .resolve_inbound(peer, ack.key().entity())
                    .ok()??;
                network_identity(world, entity)?.owner
            });
        if owner != Some(ack.owner()) {
            return Err(super::EcsIrClientApplyError::CommitInvariant(
                "input acknowledgment owner mismatch",
            ));
        }
        let field_count = field_counts
            .get(&(ack.key().entity(), ack.key().script_type_id()))
            .ok_or(super::EcsIrClientApplyError::CommitInvariant(
                "input acknowledgment has no state",
            ))?;
        if catalog
            .record(ack.key().script_type_id())
            .is_none_or(|record| record.fields().len() != *field_count)
        {
            return Err(super::EcsIrClientApplyError::CommitInvariant(
                "input acknowledgment requires complete state",
            ));
        }
    }
    Ok(())
}
