use std::collections::{BTreeMap, HashMap, VecDeque};

use acacia_core::{Entity, Resource};

use crate::core::net::ConnectionId;
use crate::replication::{NetworkEntityId, ReplicationBridgeRole};

#[path = "entity_wire.rs"]
mod wire;
pub use wire::{ScriptRpcCall, ScriptRpcWireError, MAX_SCRIPT_RPC_PAYLOAD_BYTES};

const MAX_PENDING_CALLS: usize = 1024;
const MAX_PENDING_BYTES: usize = 4 * 1024 * 1024;
const MAX_PENDING_PER_PEER: usize = 64;
const MAX_REGISTERED_METHODS: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum ScriptRpcDirection {
    Server = 0,
    Client = 1,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScriptRpcMethod {
    pub id: u64,
    pub script_type: u64,
    pub signature: u64,
    pub direction: ScriptRpcDirection,
    pub require_owner: bool,
}

/// Metadata comes from the receiving world. `input_tick` is explicitly the
/// caller's simulation claim; `received_frame` comes from the host clock.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScriptRpcContext {
    pub sender: ConnectionId,
    pub entity: Entity,
    pub network_entity: NetworkEntityId,
    pub sequence: u64,
    pub input_tick: u32,
    pub received_frame: u64,
}

pub struct ScriptRpcInvocation {
    pub context: ScriptRpcContext,
    pub method: ScriptRpcMethod,
    pub payload: Vec<u8>,
}

pub(crate) struct ScriptRpcReceipt {
    pub sender: ConnectionId,
    pub entity: Entity,
    pub received_frame: u64,
}

#[derive(Debug, Default)]
struct PeerProgress {
    last_sequence: u64,
    pending: usize,
}

#[derive(Default)]
pub struct ScriptRpcInbox {
    methods: BTreeMap<u64, ScriptRpcMethod>,
    schema_digest: u128,
    generation: u64,
    next_sequence: u64,
    peers: HashMap<ConnectionId, PeerProgress>,
    pending: VecDeque<ScriptRpcInvocation>,
    pending_bytes: usize,
}

impl Resource for ScriptRpcInbox {}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ScriptRpcError {
    #[error("script RPC method registration is invalid or conflicting")]
    InvalidMethod,
    #[error("script RPC method is not registered")]
    UnknownMethod,
    #[error("script RPC targets the wrong session role")]
    WrongDirection,
    #[error("script RPC caller does not own the target entity")]
    NotOwner,
    #[error("script RPC target is unavailable")]
    UnknownEntity,
    #[error("script RPC entity is outside the recipient's interest set")]
    EntityNotVisible,
    #[error("script RPC peer is not ready")]
    PeerNotReady,
    #[error("script RPC sequence was already consumed")]
    Replay,
    #[error("script RPC queue capacity exceeded")]
    Capacity,
    #[error("script RPC sequence space exhausted")]
    SequenceExhausted,
}

impl ScriptRpcInbox {
    pub fn register(&mut self, method: ScriptRpcMethod) -> Result<(), ScriptRpcError> {
        if method.id == 0
            || method.script_type == 0
            || method.signature == 0
            || (method.direction == ScriptRpcDirection::Client && method.require_owner)
        {
            return Err(ScriptRpcError::InvalidMethod);
        }
        if let Some(existing) = self.methods.get(&method.id) {
            return if existing == &method {
                Ok(())
            } else {
                Err(ScriptRpcError::InvalidMethod)
            };
        }
        if self.methods.len() == MAX_REGISTERED_METHODS {
            return Err(ScriptRpcError::Capacity);
        }
        self.methods.insert(method.id, method);
        let mut digest = xxhash_rust::xxh3::Xxh3::new();
        digest.update(b"acacia.script-rpc-schema\0");
        for method in self.methods.values() {
            digest.update(&method.id.to_le_bytes());
            digest.update(&method.script_type.to_le_bytes());
            digest.update(&method.signature.to_le_bytes());
            digest.update(&[method.direction as u8, u8::from(method.require_owner)]);
        }
        self.schema_digest = digest.digest128();
        Ok(())
    }

    pub(crate) fn schema_digest(&self) -> u128 {
        self.schema_digest
    }

    pub fn method(&self, id: u64) -> Option<ScriptRpcMethod> {
        self.methods.get(&id).copied()
    }

    pub(crate) fn synchronize(&mut self, generation: u64, peers: &[ConnectionId]) {
        if self.generation != generation {
            self.generation = generation;
            self.next_sequence = 0;
            self.peers.clear();
            self.pending.clear();
            self.pending_bytes = 0;
        }
        self.peers.retain(|peer, _| peers.contains(peer));
        self.pending
            .retain(|invocation| self.peers.contains_key(&invocation.context.sender));
        self.pending_bytes = self
            .pending
            .iter()
            .map(|invocation| invocation.payload.len())
            .sum();
        for &peer in peers {
            self.peers.entry(peer).or_default();
        }
    }

    pub(crate) fn allocate_sequence(&mut self) -> Result<u64, ScriptRpcError> {
        self.next_sequence = self
            .next_sequence
            .checked_add(1)
            .ok_or(ScriptRpcError::SequenceExhausted)?;
        Ok(self.next_sequence)
    }

    pub(crate) fn clear_pending(&mut self) {
        self.pending.clear();
        self.pending_bytes = 0;
        for peer in self.peers.values_mut() {
            peer.pending = 0;
        }
    }

    pub(crate) fn receive(
        &mut self,
        role: ReplicationBridgeRole,
        receipt: ScriptRpcReceipt,
        owner: Option<ConnectionId>,
        call: ScriptRpcCall,
    ) -> Result<(), ScriptRpcError> {
        let method = self
            .method(call.method())
            .ok_or(ScriptRpcError::UnknownMethod)?;
        let expected = match role {
            ReplicationBridgeRole::Server | ReplicationBridgeRole::Host => {
                ScriptRpcDirection::Server
            }
            ReplicationBridgeRole::Client => ScriptRpcDirection::Client,
            ReplicationBridgeRole::Offline => return Err(ScriptRpcError::WrongDirection),
        };
        if method.direction != expected {
            return Err(ScriptRpcError::WrongDirection);
        }
        if method.require_owner && owner != Some(receipt.sender) {
            return Err(ScriptRpcError::NotOwner);
        }
        let peer = self
            .peers
            .get_mut(&receipt.sender)
            .ok_or(ScriptRpcError::PeerNotReady)?;
        if call.sequence() <= peer.last_sequence {
            return Err(ScriptRpcError::Replay);
        }
        if peer.pending >= MAX_PENDING_PER_PEER
            || self.pending.len() >= MAX_PENDING_CALLS
            || self.pending_bytes + call.payload().len() > MAX_PENDING_BYTES
        {
            return Err(ScriptRpcError::Capacity);
        }
        peer.last_sequence = call.sequence();
        peer.pending += 1;
        self.pending_bytes += call.payload().len();
        self.pending.push_back(ScriptRpcInvocation {
            context: ScriptRpcContext {
                sender: receipt.sender,
                entity: receipt.entity,
                network_entity: call.entity(),
                sequence: call.sequence(),
                input_tick: call.input_tick(),
                received_frame: receipt.received_frame,
            },
            method,
            payload: call.payload().to_vec(),
        });
        Ok(())
    }

    pub(crate) fn pop(&mut self) -> Option<ScriptRpcInvocation> {
        let invocation = self.pending.pop_front()?;
        self.pending_bytes -= invocation.payload.len();
        if let Some(peer) = self.peers.get_mut(&invocation.context.sender) {
            peer.pending -= 1;
        }
        Some(invocation)
    }
}

#[cfg(test)]
#[path = "entity_tests.rs"]
mod tests;
