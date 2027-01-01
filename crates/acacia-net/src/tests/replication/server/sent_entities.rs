//! What a client knows once a batch with scripts was queued for it.

use std::collections::BTreeSet;
use std::num::NonZeroU64;

use super::baseline::PeerBaseline;
use super::errors::ServerReplicationError;
use super::snapshots::SentScript;
use crate::replication::entity::{MAX_ACTIVE_NETWORK_ENTITIES, NetworkEntityId};
use crate::replication::wire::{NetworkScriptKey, SnapshotBatch};

fn entity(id: u64) -> NetworkEntityId {
    NetworkEntityId::new(id).unwrap()
}

fn key(id: u64, script_type_id: u64) -> NetworkScriptKey {
    NetworkScriptKey::new(entity(id), script_type_id).unwrap()
}

fn empty_batch() -> SnapshotBatch {
    SnapshotBatch::new(
        NonZeroU64::MIN,
        Default::default(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    )
    .unwrap()
}

fn send(baseline: &mut PeerBaseline, key: NetworkScriptKey, revision: u64) {
    let sent = [(key, SentScript::new(1, revision, None))];
    baseline.apply_retained(&empty_batch(), &sent, None, None);
}

#[test]
fn a_first_script_makes_its_entity_known_and_a_later_one_replaces_what_was_sent() {
    let mut baseline = PeerBaseline::default();
    send(&mut baseline, key(3, 1), 1);
    send(&mut baseline, key(5, 1), 1);
    send(&mut baseline, key(3, 2), 2);
    send(&mut baseline, key(3, 1), 4);
    assert_eq!(baseline.known_entities, BTreeSet::from([entity(3), entity(5)]));
    let revisions = baseline.scripts.iter().map(|(key, sent)| (*key, sent.revision));
    assert!(revisions.eq([(key(3, 1), 4), (key(3, 2), 2), (key(5, 1), 1)]));
}

#[test]
fn a_script_of_an_unknown_entity_counts_towards_the_entity_limit() {
    let mut baseline = PeerBaseline::default();
    send(&mut baseline, key(1, 1), 1);
    let others = 2..=MAX_ACTIVE_NETWORK_ENTITIES as u64;
    baseline.known_entities.extend(others.map(entity));
    assert_eq!(baseline.known_entities.len(), MAX_ACTIVE_NETWORK_ENTITIES);

    let batch = empty_batch();
    let known = [key(1, 1), key(2, 1)];
    assert_eq!(baseline.preflight_retained(&batch, &known), Ok(()));
    let unknown = [known[0], key(MAX_ACTIVE_NETWORK_ENTITIES as u64 + 1, 1)];
    assert_eq!(
        baseline.preflight_retained(&batch, &unknown),
        Err(ServerReplicationError::PeerEntityBaselineLimit)
    );
}
