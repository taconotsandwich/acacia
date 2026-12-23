use super::super::MAX_REPLICATION_SERVER_SCRIPTS;
use super::*;

fn key(entity: u64, script_type_id: u64) -> NetworkScriptKey {
    NetworkScriptKey::new(NetworkEntityId::new(entity).unwrap(), script_type_id).unwrap()
}

fn batch(despawns: &[u64], removed_scripts: Vec<NetworkScriptKey>) -> SnapshotBatch {
    let despawns = despawns.iter().map(|id| NetworkEntityId::new(*id).unwrap()).collect();
    SnapshotBatch::new(
        NonZeroU64::MIN,
        Default::default(),
        Vec::new(),
        despawns,
        removed_scripts,
        Vec::new(),
    )
    .unwrap()
}

#[test]
fn a_despawn_takes_every_script_of_the_entity_and_no_other() {
    let sent = |ack| SentScript {
        input_ack: ack,
        ..SentScript::new(1, 1, None)
    };
    let ack = Some((ConnectionId(7), crate::prediction::InputSeq(3)));
    let keys = [
        key(1, u64::MAX),
        key(2, 1),
        key(2, 7),
        key(2, u64::MAX),
        key(3, 1),
        key(3, 2),
    ];
    let mut baseline = PeerBaseline::default();
    let add = |baseline: &mut PeerBaseline, scripts: &[(NetworkScriptKey, SentScript)]| {
        baseline.apply_retained(&batch(&[], Vec::new()), scripts, None, None);
    };
    add(&mut baseline, &keys.map(|key| (key, sent(ack))));
    assert_eq!(baseline.acknowledging, BTreeSet::from(keys));

    add(&mut baseline, &[(keys[5], sent(None))]);
    baseline.apply_retained(&batch(&[2], vec![keys[4]]), &[], None, None);
    assert!(baseline.scripts.keys().eq(&[keys[0], keys[5]]));
    assert_eq!(baseline.acknowledging, BTreeSet::from([keys[0]]));
}

#[test]
fn a_batch_may_fill_a_client_up_to_its_script_limit() {
    let full = (0..MAX_REPLICATION_SERVER_SCRIPTS as u64)
        .map(|index| (key(1 + index / 8, 1 + index % 8), SentScript::new(1, 1, None)));
    let baseline = PeerBaseline {
        scripts: full.collect(),
        ..PeerBaseline::default()
    };
    let new = (1..=10)
        .map(|script_type_id| key(1 << 40, script_type_id))
        .collect::<Vec<_>>();
    let known = key(9, 1);
    let batch = batch(&[2], vec![key(3, 1), key(3, 9)]);
    let with_known = |count: usize| [&[known], &new[..count]].concat();
    assert_eq!(baseline.preflight_retained(&batch, &with_known(9)), Ok(()));
    assert_eq!(
        baseline.preflight_retained(&batch, &with_known(10)),
        Err(ServerReplicationError::PeerScriptBaselineLimit)
    );
}
