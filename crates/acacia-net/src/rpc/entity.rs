use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use acacia_core::{Entity, Resource};

use crate::core::net::{ConnectionId, SessionRole};
use crate::replication::NetworkEntityId;

#[path = "entity_wire.rs"]
mod wire;
pub use wire::{MAX_SCRIPT_RPC_PAYLOAD_BYTES, ScriptRpcCall, ScriptRpcWireError};

const MAX_PENDING_CALLS: usize = 1024;
const MAX_PENDING_BYTES: usize = 4 * 1024 * 1024;
const MAX_PENDING_PER_PEER: usize = 64;
const MAX_REGISTERED_METHODS: usize = 4096;

pub use acacia_scripting_core::script_rpc::{ScriptRpcDirection, ScriptRpcMethod};

/// Metadata comes from the receiving world. `input_tick` is the caller's
/// claim: the fixed step it sent the call in, as its low 32 bits;
/// `received_frame` comes from the host clock.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RpcContext {
    pub(crate) phase: RpcPhase,
    pub(crate) sender: ConnectionId,
    pub(crate) entity: Entity,
    pub(crate) network_entity: NetworkEntityId,
    pub(crate) sequence: u64,
    pub(crate) input_tick: u32,
    pub(crate) received_frame: u64,
}

impl RpcContext {
    pub fn phase(&self) -> RpcPhase {
        self.phase
    }

    pub fn sender(&self) -> ConnectionId {
        self.sender
    }

    pub fn entity(&self) -> Entity {
        self.entity
    }

    pub fn network_entity(&self) -> u64 {
        self.network_entity.value()
    }

    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    pub fn input_tick(&self) -> u32 {
        self.input_tick
    }

    pub fn received_frame(&self) -> u64 {
        self.received_frame
    }
}

impl Resource for RpcContext {}

/// Execution origin supplied by the engine, never by a network sender.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
#[non_exhaustive]
pub enum RpcPhase {
    Authority = 0,
    Prediction = 1,
    Replay = 2,
}

pub struct ScriptRpcInvocation {
    pub(crate) attachment_identity: Option<u64>,
    pub context: RpcContext,
    pub method: ScriptRpcMethod,
    pub payload: Vec<u8>,
}

pub(crate) struct ScriptRpcReceipt {
    pub attachment_identity: Option<u64>,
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
    owned_methods: BTreeSet<u64>,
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
    #[error("script RPC requires the host callback command scope")]
    CommandsUnavailable,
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
    #[error("script RPC argument names a live entity without a network identity")]
    EntityNotNetworked,
}

#[cfg(feature = "native-script-replication")]
impl ScriptRpcError {
    pub(crate) fn into_net_error(self) -> crate::core::error::NetError {
        match self {
            ScriptRpcError::Capacity => crate::core::error::NetError::Backpressure,
            ScriptRpcError::PeerNotReady => crate::core::error::NetError::NotConnected,
            ScriptRpcError::WrongDirection
            | ScriptRpcError::NotOwner
            | ScriptRpcError::EntityNotVisible
            | ScriptRpcError::SequenceExhausted
            | ScriptRpcError::Replay => crate::core::error::NetError::Conflict,
            ScriptRpcError::InvalidMethod
            | ScriptRpcError::CommandsUnavailable
            | ScriptRpcError::UnknownMethod
            | ScriptRpcError::UnknownEntity
            | ScriptRpcError::EntityNotNetworked => crate::core::error::NetError::Transport(self.to_string()),
        }
    }
}

impl ScriptRpcInbox {
    pub fn register(&mut self, method: ScriptRpcMethod) -> Result<(), ScriptRpcError> {
        if !method.is_valid() {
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
            digest.update(&[
                method.direction as u8,
                u8::from(method.require_owner),
                u8::from(method.predict),
            ]);
        }
        self.schema_digest = digest.digest128();
        Ok(())
    }

    pub(crate) fn synchronize_owned_methods(
        &mut self,
        methods: impl IntoIterator<Item = ScriptRpcMethod>,
    ) -> Result<(), ScriptRpcError> {
        let mut candidate = Self::default();
        for method in self
            .methods
            .values()
            .filter(|method| !self.owned_methods.contains(&method.id))
        {
            candidate.register(*method)?;
        }
        for method in methods {
            candidate.register(method)?;
            candidate.owned_methods.insert(method.id);
        }
        self.methods = candidate.methods;
        self.owned_methods = candidate.owned_methods;
        self.schema_digest = candidate.schema_digest;
        Ok(())
    }

    pub(crate) fn schema_digest(&self) -> u128 {
        self.schema_digest
    }

    pub(crate) fn network_schema_digest(
        &self,
        catalog: &crate::replication::script::ScriptReplicationCatalog,
    ) -> Result<u128, ScriptRpcError> {
        if self.methods.is_empty() {
            return Ok(0);
        }
        let mut digest = xxhash_rust::xxh3::Xxh3::new();
        digest.update(b"acacia.script-rpc-schema\0");
        for method in self.methods.values() {
            let network_type = catalog
                .network_type_id(method.script_type)
                .ok_or(ScriptRpcError::InvalidMethod)?;
            digest.update(&method.id.to_le_bytes());
            digest.update(&network_type.to_le_bytes());
            digest.update(&method.signature.to_le_bytes());
            digest.update(&[
                method.direction as u8,
                u8::from(method.require_owner),
                u8::from(method.predict),
            ]);
        }
        Ok(digest.digest128())
    }

    pub(crate) fn registered_script_types(&self) -> impl Iterator<Item = u64> + '_ {
        self.methods.values().map(|method| method.script_type)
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
        self.pending_bytes = self.pending.iter().map(|invocation| invocation.payload.len()).sum();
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
        role: SessionRole,
        receipt: ScriptRpcReceipt,
        owner: Option<ConnectionId>,
        call: ScriptRpcCall,
    ) -> Result<(), ScriptRpcError> {
        let method = self.method(call.method()).ok_or(ScriptRpcError::UnknownMethod)?;
        let expected = match role {
            SessionRole::Server | SessionRole::Host => ScriptRpcDirection::Server,
            SessionRole::Client => ScriptRpcDirection::Client,
            SessionRole::Offline => return Err(ScriptRpcError::WrongDirection),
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
            attachment_identity: receipt.attachment_identity,
            context: RpcContext {
                phase: RpcPhase::Authority,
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

    pub(crate) fn is_script_method(&self, method: u64) -> bool {
        self.owned_methods.contains(&method)
    }

    pub(crate) fn pending_len(&self) -> usize {
        self.pending.len()
    }

    pub(crate) fn retain_pending(&mut self, invocation: ScriptRpcInvocation) {
        if let Some(peer) = self.peers.get_mut(&invocation.context.sender) {
            peer.pending += 1;
            self.pending_bytes += invocation.payload.len();
            self.pending.push_back(invocation);
        }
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
#[path = "../tests/rpc/entity/mod.rs"]
mod tests;
