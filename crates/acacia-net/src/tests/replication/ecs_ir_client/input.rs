use super::*;
use crate::prediction::InputSeq;
use crate::replication::ecs_ir_wire::{EcsIrInputAck, EcsIrMessage, EcsIrWireError};
use crate::replication::{EcsIrEntityOwner, decode_ecs_ir_message, encode_ecs_ir_message};

fn with_ack(batch: EcsIrSnapshotBatch, owner: u64) -> EcsIrSnapshotBatch {
    let snapshot = crate::replication::script::decode_script_snapshot(&batch.scripts()[0]).unwrap();
    batch
        .with_input_acks(vec![
            EcsIrInputAck::new(
                EcsIrScriptKey::new(snapshot.entity(), snapshot.script_type_id()).unwrap(),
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
    let batch = with_ack(fixture.snapshot_batch(1), 7);
    let message = EcsIrMessage::Snapshot(batch.clone());
    let bytes = encode_ecs_ir_message(&message).unwrap();
    assert_eq!(decode_ecs_ir_message(&bytes).unwrap(), message);
    let start = bytes.len() - EcsIrInputAck::ENCODED_LEN;
    for range in [start + 16..start + 24, start + 28..start + 32] {
        let mut malformed = bytes.clone();
        if range.start == start + 16 {
            malformed[range].fill(0);
        } else {
            malformed[range].fill(1);
        }
        assert_eq!(
            decode_ecs_ir_message(&malformed),
            Err(EcsIrWireError::InvalidInputAck)
        );
    }
    assert!(decode_ecs_ir_message(&bytes[..bytes.len() - 1]).is_err());
    let mut trailing = bytes;
    trailing.push(0);
    assert_eq!(
        decode_ecs_ir_message(&trailing),
        Err(EcsIrWireError::TrailingBytes)
    );
    let ack = batch.input_acks()[0];
    assert_eq!(
        batch.clone().with_input_acks(vec![ack, ack]),
        Err(EcsIrWireError::InvalidInputAck)
    );
    assert_eq!(
        EcsIrSnapshotBatch::new(
            NonZeroU64::MIN,
            Default::default(),
            vec![],
            vec![],
            vec![],
            vec![]
        )
        .unwrap()
        .with_input_acks(vec![ack]),
        Err(EcsIrWireError::InvalidInputAck)
    );
}

#[test]
fn input_ack_owner_is_checked_before_any_state_is_published() {
    let mut fixture = Fixture::new();
    let batch = fixture
        .snapshot_batch(1)
        .with_owners(vec![
            EcsIrEntityOwner::new(fixture.network_id, Some(fixture.peer)).unwrap(),
        ])
        .unwrap();
    let invalid = with_ack(batch.clone(), 42);
    assert!(
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &invalid)
            .is_err()
    );
    assert_eq!(fixture.world.alive_count(), 0);
    assert_eq!(fixture.client.last_applied(fixture.peer), None);
    fixture
        .client
        .apply_snapshot(
            &mut fixture.world,
            fixture.peer,
            &fixture.catalog,
            &with_ack(batch, 7),
        )
        .unwrap();
    assert_eq!(
        fixture.client.last_applied(fixture.peer),
        Some(NonZeroU64::MIN)
    );
}

#[test]
fn input_ack_cannot_confirm_a_partial_script_state() {
    let mut fixture = Fixture::new();
    let batch = fixture.snapshot_batch(1);
    let snapshot = crate::replication::script::decode_script_snapshot(&batch.scripts()[0]).unwrap();
    assert!(snapshot.fields().len() > 1);
    let partial = ScriptSnapshot::try_new(
        snapshot.entity(),
        snapshot.script_type_id(),
        snapshot.layout_id(),
        snapshot.network_schema_id(),
        vec![snapshot.fields()[0].clone()],
        None,
    )
    .unwrap();
    let batch = EcsIrSnapshotBatch::new(
        NonZeroU64::MIN,
        Default::default(),
        batch.spawns().to_vec(),
        vec![],
        vec![],
        vec![encode_script_snapshot(&partial).unwrap()],
    )
    .unwrap()
    .with_owners(vec![
        EcsIrEntityOwner::new(fixture.network_id, Some(fixture.peer)).unwrap(),
    ])
    .unwrap();
    assert!(
        fixture
            .client
            .apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &with_ack(batch, 7)
            )
            .is_err()
    );
    assert_eq!(fixture.world.alive_count(), 0);
    assert_eq!(fixture.client.last_applied(fixture.peer), None);
}

#[test]
fn snapshot_time_cannot_regress_until_peer_cleanup() {
    use crate::replication::EcsIrSnapshotTime;
    let mut fixture = Fixture::new();
    let stamp = |batch: EcsIrSnapshotBatch, tick, elapsed_nanos| {
        EcsIrSnapshotBatch::new(
            batch.sequence(),
            EcsIrSnapshotTime {
                tick,
                elapsed_nanos,
            },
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
        let invalid = stamp(
            fixture.snapshot_batch_with_health(2, 42, false),
            tick,
            elapsed,
        );
        assert!(
            fixture
                .client
                .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &invalid)
                .is_err()
        );
        assert_eq!(
            fixture.client.last_applied(fixture.peer),
            Some(NonZeroU64::MIN)
        );
    }
    let next = stamp(fixture.snapshot_batch_with_health(2, 42, false), 10, 1_000);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &next)
        .unwrap();
    fixture
        .client
        .clear_peer(&mut fixture.world, fixture.peer)
        .unwrap();
    let restarted = fixture.snapshot_batch(1);
    fixture
        .client
        .apply_snapshot(
            &mut fixture.world,
            fixture.peer,
            &fixture.catalog,
            &restarted,
        )
        .unwrap();
}
