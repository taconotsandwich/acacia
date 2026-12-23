use super::*;
use crate::core::net_serializable::NetWriter;

pub(super) fn encode_snapshot(output: &mut Vec<u8>, batch: &SnapshotBatch) -> Result<(), ReplicationWireError> {
    output.extend_from_slice(&batch.sequence.get().to_le_bytes());
    output.extend_from_slice(&batch.time.tick.to_le_bytes());
    output.extend_from_slice(&batch.time.elapsed_nanos.to_le_bytes());
    write_count(output, batch.spawns.len())?;
    for id in &batch.spawns {
        output.extend_from_slice(&id.value().to_le_bytes());
    }
    write_count(output, batch.despawns.len())?;
    for id in &batch.despawns {
        output.extend_from_slice(&id.value().to_le_bytes());
    }
    write_count(output, batch.removed_scripts.len())?;
    for removal in &batch.removed_scripts {
        output.extend_from_slice(&removal.entity.value().to_le_bytes());
        output.extend_from_slice(&removal.script_type_id.get().to_le_bytes());
    }
    write_count(output, batch.scripts.len())?;
    for script in &batch.scripts {
        NetWriter::new(output).write_seq_len(script.len());
        checked_extend(output, script)?;
    }
    write_count(output, batch.owners.len())?;
    for owner in &batch.owners {
        output.extend_from_slice(&owner.entity().value().to_le_bytes());
        output.extend_from_slice(&owner.owner().map_or(0, |owner| owner.0).to_le_bytes());
    }
    write_count(output, batch.nodes.len())?;
    for node in &batch.nodes {
        node.encode(output);
    }
    write_count(output, batch.input_acks.len())?;
    for ack in &batch.input_acks {
        ack.encode(output);
    }
    Ok(())
}

pub(super) fn decode_snapshot(bytes: &[u8]) -> Result<SnapshotBatch, ReplicationWireError> {
    let mut cursor = Cursor::new(bytes);
    let sequence = NonZeroU64::new(cursor.read_u64()?).ok_or(ReplicationWireError::ZeroSequence)?;
    let time = SnapshotTime {
        tick: cursor.read_u64()?,
        elapsed_nanos: cursor.read_u64()?,
    };
    let spawn_count = cursor.read_count(
        MAX_STRUCTURAL_ENTITIES_PER_MESSAGE,
        ReplicationWireError::StructuralLimit,
    )?;
    let spawns = cursor.read_identities(spawn_count)?;
    let remaining_structural = MAX_STRUCTURAL_ENTITIES_PER_MESSAGE
        .checked_sub(spawn_count)
        .ok_or(ReplicationWireError::StructuralLimit)?;
    let despawn_count = cursor.read_count(remaining_structural, ReplicationWireError::StructuralLimit)?;
    let despawns = cursor.read_identities(despawn_count)?;
    let removal_count = cursor.read_count(MAX_SCRIPT_SNAPSHOTS_PER_BATCH, ReplicationWireError::ScriptLimit)?;
    let required_removal_bytes = removal_count
        .checked_mul(16)
        .ok_or(ReplicationWireError::LengthOverflow)?;
    if cursor.remaining() < required_removal_bytes {
        return Err(ReplicationWireError::Truncated);
    }
    let mut removed_scripts = Vec::with_capacity(removal_count);
    for _ in 0..removal_count {
        let entity = NetworkEntityId::new(cursor.read_u64()?).ok_or(ReplicationWireError::InvalidHeader)?;
        removed_scripts.push(NetworkScriptKey::new(entity, cursor.read_u64()?)?);
    }
    let remaining_scripts = MAX_SCRIPT_SNAPSHOTS_PER_BATCH
        .checked_sub(removal_count)
        .ok_or(ReplicationWireError::ScriptLimit)?;
    let script_count = cursor.read_count(remaining_scripts, ReplicationWireError::ScriptLimit)?;
    let scripts = cursor.read_scripts(script_count)?;
    let owner_count = cursor.read_count(
        MAX_STRUCTURAL_ENTITIES_PER_MESSAGE,
        ReplicationWireError::StructuralLimit,
    )?;
    if cursor.remaining() < owner_count * 16 {
        return Err(ReplicationWireError::Truncated);
    }
    let mut owners = Vec::with_capacity(owner_count);
    for _ in 0..owner_count {
        let entity = NetworkEntityId::new(cursor.read_u64()?).ok_or(ReplicationWireError::InvalidHeader)?;
        let raw = cursor.read_u64()?;
        let owner = (raw != 0).then_some(crate::core::net::ConnectionId(raw));
        owners.push(NetworkEntityOwner::new(entity, owner)?);
    }
    let node_count = cursor.read_count(
        MAX_STRUCTURAL_ENTITIES_PER_MESSAGE,
        ReplicationWireError::StructuralLimit,
    )?;
    if cursor.remaining() < node_count * 19 {
        return Err(ReplicationWireError::Truncated);
    }
    let mut nodes = Vec::with_capacity(node_count);
    for _ in 0..node_count {
        nodes.push(ReplicatedNode::decode(&mut cursor)?);
    }
    let ack_count = cursor.read_count(script_count, ReplicationWireError::InvalidInputAck)?;
    if cursor.remaining() < ack_count * InputAck::ENCODED_LEN {
        return Err(ReplicationWireError::Truncated);
    }
    let mut input_acks = Vec::with_capacity(ack_count);
    for _ in 0..ack_count {
        input_acks.push(InputAck::decode(&mut cursor)?);
    }
    cursor.finish()?;
    SnapshotBatch::new(sequence, time, spawns, despawns, removed_scripts, scripts)?
        .with_owners(owners)?
        .with_nodes(nodes)?
        .with_input_acks(input_acks)
}
