use std::collections::{HashMap, HashSet, VecDeque};

use acacia_core::Resource;
use acacia_ecs::World;

use crate::core::net::ConnectionId;

use super::super::bridge::{ReplicationBridgeRole, ReplicationBridgeSession};
use super::super::ecs_ir_client::EcsIrClientReplication;
use super::super::ecs_ir_server::EcsIrServerReplication;
use super::super::ecs_ir_wire::{EcsIrAck, EcsIrMessage};
use super::super::schema::{SchemaGeneration, ScriptSchemaAccept, ScriptSchemaHandshake};
use super::super::script::ScriptReplicationCatalog;
use super::status::EcsIrReplicationStatus;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct SessionIdentity {
    pub(super) role: ReplicationBridgeRole,
    pub(super) generation: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct CatalogSourceIdentity {
    pub(super) field_map_instance: u64,
    pub(super) registration_revision: u64,
    pub(super) rpc_schema_digest: u128,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PendingReply {
    SchemaAccept(ScriptSchemaAccept),
    Ack(EcsIrAck),
}

impl PendingReply {
    pub(super) fn into_message(self) -> EcsIrMessage {
        match self {
            Self::SchemaAccept(acceptance) => EcsIrMessage::SchemaAccept(acceptance),
            Self::Ack(ack) => EcsIrMessage::Ack(ack),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct PendingPeerReply {
    pub(super) peer: ConnectionId,
    pub(super) reply: PendingReply,
}

#[derive(Default)]
pub(super) struct PendingReplyQueues {
    by_peer: HashMap<ConnectionId, VecDeque<PendingReply>>,
    ready: VecDeque<ConnectionId>,
    len: usize,
}

impl PendingReplyQueues {
    pub(super) fn len(&self) -> usize {
        self.len
    }

    pub(super) fn peer_len(&self, peer: ConnectionId) -> usize {
        self.by_peer.get(&peer).map_or(0, VecDeque::len)
    }

    pub(super) fn peer_count(&self) -> usize {
        self.ready.len()
    }

    pub(super) fn push(&mut self, peer: ConnectionId, reply: PendingReply) {
        let queue = self.by_peer.entry(peer).or_insert_with(|| {
            self.ready.push_back(peer);
            VecDeque::new()
        });
        queue.push_back(reply);
        self.len += 1;
    }

    pub(super) fn front(&self) -> Option<PendingPeerReply> {
        let peer = *self.ready.front()?;
        let reply = *self
            .by_peer
            .get(&peer)
            .and_then(|queue| queue.front())
            .expect("ready pending-reply peer has no queued reply");
        Some(PendingPeerReply { peer, reply })
    }

    pub(super) fn complete_front(&mut self, peer: ConnectionId) {
        assert_eq!(self.ready.pop_front(), Some(peer));
        let empty = {
            let queue = self
                .by_peer
                .get_mut(&peer)
                .expect("ready pending-reply peer disappeared");
            queue
                .pop_front()
                .expect("ready pending-reply peer has no queued reply");
            queue.is_empty()
        };
        self.len -= 1;
        if empty {
            self.by_peer.remove(&peer);
        } else {
            self.ready.push_back(peer);
        }
    }

    pub(super) fn rotate_front(&mut self, peer: ConnectionId) {
        assert_eq!(self.ready.pop_front(), Some(peer));
        self.ready.push_back(peer);
    }

    pub(super) fn remove_peer(&mut self, peer: ConnectionId) -> usize {
        let removed = self.by_peer.remove(&peer).map_or(0, |queue| queue.len());
        if removed != 0 {
            self.ready.retain(|queued| *queued != peer);
            self.len -= removed;
        }
        removed
    }

    pub(super) fn clear(&mut self) {
        self.by_peer.clear();
        self.ready.clear();
        self.len = 0;
    }
}

#[derive(Default)]
pub(super) struct EcsIrRuntimeState {
    pub(super) pending_assets: super::pending_assets::PendingAssets,
    pub(super) initial_state: super::readiness::InitialStateProgress,
    pub(super) session: Option<SessionIdentity>,
    pub(super) catalog_source: Option<CatalogSourceIdentity>,
    pub(super) catalog: Option<ScriptReplicationCatalog>,
    pub(super) catalog_usable: bool,
    pub(super) handshake: Option<ScriptSchemaHandshake<ConnectionId>>,
    pub(super) peers: HashSet<ConnectionId>,
    pub(super) offers_sent: HashSet<ConnectionId>,
    pub(super) accepted_generations: HashMap<ConnectionId, SchemaGeneration>,
    pub(super) pending_replies: PendingReplyQueues,
    pub(super) cleanup_pending_peers: HashSet<ConnectionId>,
    pub(super) last_catalog_error: Option<String>,
}

impl Resource for EcsIrRuntimeState {}

impl EcsIrRuntimeState {
    pub(super) fn role(&self) -> ReplicationBridgeRole {
        self.session
            .map_or(ReplicationBridgeRole::Offline, |session| session.role)
    }

    pub(super) fn ready_peers(&self) -> Vec<ConnectionId> {
        let Some(handshake) = self.handshake.as_ref() else {
            return Vec::new();
        };
        let mut peers = self
            .peers
            .iter()
            .copied()
            .filter(|peer| handshake.is_ready(*peer))
            .collect::<Vec<_>>();
        peers.sort_unstable_by_key(|peer| peer.0);
        peers
    }
}

pub(super) struct RuntimeResources {
    pub(super) bridge: ReplicationBridgeSession,
    pub(super) runtime: EcsIrRuntimeState,
    pub(super) client: EcsIrClientReplication,
    pub(super) server: EcsIrServerReplication,
    pub(super) status: EcsIrReplicationStatus,
}

impl RuntimeResources {
    pub(super) fn take(world: &mut World) -> Option<Self> {
        let bridge = world.get_resource::<ReplicationBridgeSession>()?.clone();
        let runtime = world
            .remove_resource::<EcsIrRuntimeState>()
            .unwrap_or_default();
        let client = world
            .remove_resource::<EcsIrClientReplication>()
            .unwrap_or_default();
        let server = world
            .remove_resource::<EcsIrServerReplication>()
            .unwrap_or_default();
        let status = world
            .remove_resource::<EcsIrReplicationStatus>()
            .unwrap_or_default();
        Some(Self {
            bridge,
            runtime,
            client,
            server,
            status,
        })
    }

    pub(super) fn restore(self, world: &mut World) {
        world.insert_resource(self.runtime);
        world.insert_resource(self.client);
        world.insert_resource(self.server);
        world.insert_resource(self.status);
    }
}
