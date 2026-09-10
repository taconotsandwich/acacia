use super::{Cursor, EcsIrScriptKey, EcsIrSnapshotBatch, EcsIrWireError};
use crate::core::net::ConnectionId;
use crate::prediction::InputSeq;
use std::collections::BTreeSet;

/// The input confirmed by the complete script state in this same snapshot batch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EcsIrInputAck {
    key: EcsIrScriptKey,
    owner: ConnectionId,
    sequence: InputSeq,
}

impl EcsIrInputAck {
    pub const ENCODED_LEN: usize = 32;

    pub fn new(
        key: EcsIrScriptKey,
        owner: ConnectionId,
        sequence: InputSeq,
    ) -> Result<Self, EcsIrWireError> {
        if owner.0 == 0 {
            return Err(EcsIrWireError::InvalidInputAck);
        }
        Ok(Self {
            key,
            owner,
            sequence,
        })
    }

    pub const fn key(self) -> EcsIrScriptKey {
        self.key
    }
    pub const fn owner(self) -> ConnectionId {
        self.owner
    }
    pub const fn sequence(self) -> InputSeq {
        self.sequence
    }

    pub(crate) fn encode(self, output: &mut Vec<u8>) {
        output.extend_from_slice(&self.key.entity().get().to_le_bytes());
        output.extend_from_slice(&self.key.script_type_id().to_le_bytes());
        output.extend_from_slice(&self.owner.0.to_le_bytes());
        output.extend_from_slice(&self.sequence.0.to_le_bytes());
        output.extend_from_slice(&0_u32.to_le_bytes());
    }

    pub(super) fn decode(cursor: &mut Cursor<'_>) -> Result<Self, EcsIrWireError> {
        let entity = super::NetworkEntityId::new(cursor.read_u64()?)
            .ok_or(EcsIrWireError::InvalidInputAck)?;
        let key = EcsIrScriptKey::new(entity, cursor.read_u64()?)?;
        let owner = ConnectionId(cursor.read_u64()?);
        let sequence = InputSeq(cursor.read_u32()?);
        if cursor.read_u32()? != 0 {
            return Err(EcsIrWireError::InvalidInputAck);
        }
        Self::new(key, owner, sequence)
    }
}

pub(super) fn validate(
    batch: &EcsIrSnapshotBatch,
    acks: &[EcsIrInputAck],
) -> Result<(), EcsIrWireError> {
    if acks.len() > batch.scripts.len() {
        return Err(EcsIrWireError::InvalidInputAck);
    }
    if acks.is_empty() {
        return Ok(());
    }
    let mut scripts = BTreeSet::new();
    for bytes in &batch.scripts {
        let snapshot = crate::replication::script::decode_script_snapshot(bytes)
            .map_err(|_| EcsIrWireError::InvalidInputAck)?;
        scripts.insert(EcsIrScriptKey::new(
            snapshot.entity(),
            snapshot.script_type_id(),
        )?);
    }
    for (index, ack) in acks.iter().enumerate() {
        if (index > 0 && acks[index - 1].key >= ack.key)
            || !scripts.contains(&ack.key)
            || batch.despawns.binary_search(&ack.key.entity()).is_ok()
            || batch.removed_scripts.binary_search(&ack.key).is_ok()
        {
            return Err(EcsIrWireError::InvalidInputAck);
        }
    }
    Ok(())
}
