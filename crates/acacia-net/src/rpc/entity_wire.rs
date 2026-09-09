use std::num::NonZeroU64;

use crate::replication::NetworkEntityId;

pub const MAX_SCRIPT_RPC_PAYLOAD_BYTES: usize = 64 * 1024;
const HEADER_BYTES: usize = 32;

/// An entity method invocation. Sender identity and receipt time are supplied by
/// the receiving world, never decoded from the caller's payload.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptRpcCall {
    entity: NetworkEntityId,
    method: NonZeroU64,
    sequence: NonZeroU64,
    input_tick: u32,
    payload: Vec<u8>,
}

impl ScriptRpcCall {
    pub fn new(
        entity: NetworkEntityId,
        method: u64,
        sequence: u64,
        input_tick: u32,
        payload: Vec<u8>,
    ) -> Result<Self, ScriptRpcWireError> {
        let method = NonZeroU64::new(method).ok_or(ScriptRpcWireError::ZeroIdentity)?;
        let sequence = NonZeroU64::new(sequence).ok_or(ScriptRpcWireError::ZeroIdentity)?;
        if payload.len() > MAX_SCRIPT_RPC_PAYLOAD_BYTES {
            return Err(ScriptRpcWireError::PayloadLimit);
        }
        Ok(Self {
            entity,
            method,
            sequence,
            input_tick,
            payload,
        })
    }

    pub const fn entity(&self) -> NetworkEntityId {
        self.entity
    }
    pub const fn method(&self) -> u64 {
        self.method.get()
    }
    pub const fn sequence(&self) -> u64 {
        self.sequence.get()
    }
    /// The sender's simulation tick, not an authenticated server clock.
    pub const fn input_tick(&self) -> u32 {
        self.input_tick
    }
    pub fn payload(&self) -> &[u8] {
        &self.payload
    }

    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(HEADER_BYTES + self.payload.len());
        bytes.extend_from_slice(&self.entity.get().to_le_bytes());
        bytes.extend_from_slice(&self.method.get().to_le_bytes());
        bytes.extend_from_slice(&self.sequence.get().to_le_bytes());
        bytes.extend_from_slice(&self.input_tick.to_le_bytes());
        bytes.extend_from_slice(&(self.payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&self.payload);
        bytes
    }

    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, ScriptRpcWireError> {
        if bytes.len() < HEADER_BYTES {
            return Err(ScriptRpcWireError::Length);
        }
        if bytes.len() > HEADER_BYTES + MAX_SCRIPT_RPC_PAYLOAD_BYTES {
            return Err(ScriptRpcWireError::PayloadLimit);
        }
        let entity = u64::from_le_bytes(bytes[0..8].try_into().unwrap());
        let method = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
        let sequence = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
        let input_tick = u32::from_le_bytes(bytes[24..28].try_into().unwrap());
        let length = u32::from_le_bytes(bytes[28..32].try_into().unwrap()) as usize;
        if length > MAX_SCRIPT_RPC_PAYLOAD_BYTES {
            return Err(ScriptRpcWireError::PayloadLimit);
        }
        if length != bytes.len() - HEADER_BYTES {
            return Err(ScriptRpcWireError::Length);
        }
        Self::new(
            NetworkEntityId::new(entity).ok_or(ScriptRpcWireError::ZeroIdentity)?,
            method,
            sequence,
            input_tick,
            bytes[HEADER_BYTES..].to_vec(),
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ScriptRpcWireError {
    #[error("script RPC identity and sequence must be nonzero")]
    ZeroIdentity,
    #[error("script RPC payload exceeds its limit")]
    PayloadLimit,
    #[error("script RPC payload length does not match its header")]
    Length,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_width_identity_and_sequence_round_trip() {
        let call = ScriptRpcCall::new(
            NetworkEntityId::new(u64::MAX).unwrap(),
            u64::MAX - 1,
            u64::MAX,
            u32::MAX,
            vec![1, 2, 3],
        )
        .unwrap();
        assert_eq!(ScriptRpcCall::decode(&call.encode()).unwrap(), call);
    }

    #[test]
    fn reject_unbounded_truncated_and_noncanonical_calls() {
        let call = ScriptRpcCall::new(NetworkEntityId::new(1).unwrap(), 2, 3, 4, vec![5]).unwrap();
        let bytes = call.encode();
        for end in 0..bytes.len() {
            assert!(ScriptRpcCall::decode(&bytes[..end]).is_err());
        }
        for offset in [0, 8, 16] {
            let mut invalid = bytes.clone();
            invalid[offset..offset + 8].fill(0);
            assert_eq!(
                ScriptRpcCall::decode(&invalid),
                Err(ScriptRpcWireError::ZeroIdentity)
            );
        }
        let mut invalid = bytes.clone();
        invalid.extend_from_slice(&[6]);
        assert_eq!(
            ScriptRpcCall::decode(&invalid),
            Err(ScriptRpcWireError::Length)
        );
        invalid = bytes;
        invalid[28..32].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(
            ScriptRpcCall::decode(&invalid),
            Err(ScriptRpcWireError::PayloadLimit)
        );
    }
}
