use super::{Cursor, NetworkScriptKey, ReplicationWireError, SnapshotBatch};
use crate::core::net::ConnectionId;
use crate::prediction::InputSeq;

/// The input confirmed by the complete script state in this same snapshot batch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InputAck {
    key: NetworkScriptKey,
    owner: ConnectionId,
    sequence: InputSeq,
}

impl InputAck {
    pub const ENCODED_LEN: usize = 32;

    pub fn new(key: NetworkScriptKey, owner: ConnectionId, sequence: InputSeq) -> Result<Self, ReplicationWireError> {
        if owner.0 == 0 {
            return Err(ReplicationWireError::InvalidInputAck);
        }
        Ok(Self { key, owner, sequence })
    }

    pub const fn key(self) -> NetworkScriptKey {
        self.key
    }
    pub const fn owner(self) -> ConnectionId {
        self.owner
    }
    pub const fn sequence(self) -> InputSeq {
        self.sequence
    }

    pub(crate) fn encode(self, output: &mut Vec<u8>) {
        output.extend_from_slice(&self.key.entity().value().to_le_bytes());
        output.extend_from_slice(&self.key.script_type_id().to_le_bytes());
        output.extend_from_slice(&self.owner.0.to_le_bytes());
        output.extend_from_slice(&self.sequence.0.to_le_bytes());
        output.extend_from_slice(&0_u32.to_le_bytes());
    }

    pub(super) fn decode(cursor: &mut Cursor<'_>) -> Result<Self, ReplicationWireError> {
        let entity = super::NetworkEntityId::new(cursor.read_u64()?).ok_or(ReplicationWireError::InvalidInputAck)?;
        let key = NetworkScriptKey::new(entity, cursor.read_u64()?)?;
        let owner = ConnectionId(cursor.read_u64()?);
        let sequence = InputSeq(cursor.read_u32()?);
        if cursor.read_u32()? != 0 {
            return Err(ReplicationWireError::InvalidInputAck);
        }
        Self::new(key, owner, sequence)
    }
}

/// Checks what a batch shows of its acknowledgments without its schema: their
/// number, their order, and no script that the batch takes away. Whether each
/// has a script in the batch shows once the scripts are read.
pub(super) fn validate(batch: &SnapshotBatch, acks: &[InputAck]) -> Result<(), ReplicationWireError> {
    if acks.len() > batch.scripts.len() {
        return Err(ReplicationWireError::InvalidInputAck);
    }
    for (index, ack) in acks.iter().enumerate() {
        if (index > 0 && acks[index - 1].key >= ack.key)
            || batch.despawns.binary_search(&ack.key.entity()).is_ok()
            || batch.removed_scripts.binary_search(&ack.key).is_ok()
        {
            return Err(ReplicationWireError::InvalidInputAck);
        }
    }
    Ok(())
}
