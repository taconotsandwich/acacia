use super::partial::keep_fields;
use super::*;
use crate::prediction::InputSeq;
use crate::replication::script::ScriptReplicationError;
use crate::replication::wire::{InputAck, ReplicationMessage, ReplicationWireError};
use crate::replication::{NetworkEntityOwner, decode_replication_message, encode_replication_message};

fn with_ack(fixture: &Fixture, batch: SnapshotBatch, owner: u64) -> SnapshotBatch {
    let script_type = fixture.catalog.network_type_id(SCRIPT_TYPE_ID).unwrap();
    batch
        .with_input_acks(vec![
            InputAck::new(
                NetworkScriptKey::new(fixture.network_id, script_type).unwrap(),
                ConnectionId(owner),
                InputSeq(u32::MAX),
            )
            .unwrap(),
        ])
        .unwrap()
}

#[test]
fn input_ack_wire_keeps_state_and_rejects_malformed_receipts() {
    let fixture = Fixture::new();
    let batch = with_ack(&fixture, fixture.snapshot_batch(1), 7);
    let message = ReplicationMessage::Snapshot(batch.clone());
    let bytes = encode_replication_message(&message).unwrap();
    assert_eq!(decode_replication_message(&bytes).unwrap(), message);
    let start = bytes.len() - InputAck::ENCODED_LEN;
    for range in [start + 16..start + 24, start + 28..start + 32] {
        let mut malformed = bytes.clone();
        if range.start == start + 16 {
            malformed[range].fill(0);
        } else {
            malformed[range].fill(1);
        }
        assert_eq!(
            decode_replication_message(&malformed),
            Err(ReplicationWireError::InvalidInputAck)
        );
    }
    assert!(decode_replication_message(&bytes[..bytes.len() - 1]).is_err());
    let mut trailing = bytes;
    trailing.push(0);
    assert_eq!(
        decode_replication_message(&trailing),
        Err(ReplicationWireError::TrailingBytes)
    );
    let ack = batch.input_acks()[0];
    assert_eq!(
        batch.clone().with_input_acks(vec![ack, ack]),
        Err(ReplicationWireError::InvalidInputAck)
    );
    assert_eq!(
        SnapshotBatch::new(NonZeroU64::MIN, Default::default(), vec![], vec![], vec![], vec![])
            .unwrap()
            .with_input_acks(vec![ack]),
        Err(ReplicationWireError::InvalidInputAck)
    );
}

#[test]
fn input_ack_owner_is_checked_before_any_state_is_published() {
    let mut fixture = Fixture::new();
    let batch = fixture
        .snapshot_batch(1)
        .with_owners(vec![
            NetworkEntityOwner::new(fixture.network_id, Some(fixture.peer)).unwrap(),
        ])
        .unwrap();
    let invalid = with_ack(&fixture, batch.clone(), 42);
    assert!(
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &invalid)
            .is_err()
    );
    assert_eq!(fixture.world.alive_count(), 0);
    assert_eq!(fixture.client.last_applied(fixture.peer), None);
    let valid = with_ack(&fixture, batch, 7);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &valid)
        .unwrap();
    assert_eq!(fixture.client.last_applied(fixture.peer), Some(NonZeroU64::MIN));
}

#[test]
fn input_ack_cannot_confirm_a_partial_script_state() {
    let mut fixture = Fixture::new();
    let owned = |batch: SnapshotBatch| {
        let owner = NetworkEntityOwner::new(fixture.network_id, Some(fixture.peer)).unwrap();
        batch.with_owners(vec![owner]).unwrap()
    };
    let initial = owned(fixture.snapshot_batch(1));
    let whole = fixture.snapshot_batch_with_health(2, 5, false);
    let partial = keep_fields(&fixture.catalog, &whole, &[1]);
    let acknowledged = with_ack(&fixture, owned(partial.clone()), 7);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let refusal = fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &acknowledged);
    assert!(matches!(
        refusal,
        Err(ClientApplyError::IncompleteScript { entity, script_type_id: SCRIPT_TYPE_ID, field_id })
            if entity == fixture.network_id && field_id.get() == 2
    ));
    assert_eq!(fixture.client.last_applied(fixture.peer), Some(NonZeroU64::MIN));
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &partial)
        .unwrap();
}

#[test]
fn input_ack_without_its_script_publishes_nothing() {
    let mut fixture = Fixture::new();
    let other = NetworkEntityId::new(10).unwrap();
    let script_type = fixture.catalog.network_type_id(SCRIPT_TYPE_ID).unwrap();
    let ack = |entity| {
        let key = NetworkScriptKey::new(entity, script_type).unwrap();
        InputAck::new(key, fixture.peer, InputSeq(1)).unwrap()
    };
    let batch = fixture
        .snapshot_batch(1)
        .with_owners(vec![
            NetworkEntityOwner::new(fixture.network_id, Some(fixture.peer)).unwrap(),
        ])
        .unwrap()
        .with_input_acks(vec![ack(other)])
        .unwrap();
    assert!(matches!(
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch),
        Err(ClientApplyError::Script(ScriptReplicationError::InvalidMetadata(_)))
    ));
    assert_eq!(fixture.world.alive_count(), 0);
    assert_eq!(fixture.client.last_applied(fixture.peer), None);
}

#[test]
fn a_batch_cannot_both_hold_a_script_and_take_it_away() {
    let mut fixture = Fixture::new();
    let first = fixture.snapshot_batch(1);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &first)
        .unwrap();
    let update = fixture.snapshot_batch_with_health(2, 5, false);
    let network_id = fixture.network_id;
    let script_type = fixture.catalog.network_type_id(SCRIPT_TYPE_ID).unwrap();
    let mut refusal = |despawns, removals| {
        let batch = SnapshotBatch::new(
            update.sequence(),
            update.time(),
            vec![],
            despawns,
            removals,
            update.scripts().to_vec(),
        )
        .unwrap();
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
            .unwrap_err()
    };
    assert!(matches!(
        refusal(vec![network_id], vec![]),
        ClientApplyError::StateForDespawn(refused) if refused == network_id
    ));
    let removal = NetworkScriptKey::new(network_id, script_type).unwrap();
    let ClientApplyError::ConflictingScriptMutation { entity, script_type_id } = refusal(vec![], vec![removal]) else {
        panic!("a script both held and removed must be a conflict");
    };
    assert_eq!((entity, script_type_id), (network_id, SCRIPT_TYPE_ID));
    assert_eq!(fixture.client.last_applied(fixture.peer), Some(NonZeroU64::MIN));
}

#[test]
fn snapshot_time_cannot_regress_until_peer_cleanup() {
    use crate::replication::SnapshotTime;
    let mut fixture = Fixture::new();
    let stamp = |batch: SnapshotBatch, tick, elapsed_nanos| {
        SnapshotBatch::new(
            batch.sequence(),
            SnapshotTime { tick, elapsed_nanos },
            batch.spawns().to_vec(),
            batch.despawns().to_vec(),
            batch.removed_scripts().to_vec(),
            batch.scripts().to_vec(),
        )
        .unwrap()
    };
    let initial = stamp(fixture.snapshot_batch(1), 10, 1_000);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    for (tick, elapsed) in [(9, 1_000), (10, 999)] {
        let invalid = stamp(fixture.snapshot_batch_with_health(2, 42, false), tick, elapsed);
        assert!(
            fixture
                .client
                .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &invalid)
                .is_err()
        );
        assert_eq!(fixture.client.last_applied(fixture.peer), Some(NonZeroU64::MIN));
    }
    let next = stamp(fixture.snapshot_batch_with_health(2, 42, false), 10, 1_000);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &next)
        .unwrap();
    fixture.client.clear_peer(&mut fixture.world, fixture.peer).unwrap();
    let restarted = fixture.snapshot_batch(1);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &restarted)
        .unwrap();
}
