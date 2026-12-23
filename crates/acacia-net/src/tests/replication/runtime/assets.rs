use super::super::pending_assets::{PendingAssets, WaitingBatch};
use super::*;
use crate::core::clock::Instant;
use crate::replication::bridge::{MAX_REPLICATION_BRIDGE_BYTES_PER_PEER, ReplicationBridgeBatch};
use crate::replication::wire::{ReplicatedNode, ReplicatedNodeSource, SnapshotBatch};
use crate::replication::{ClientReplication, NetworkEntityId};
use acacia_core::AssetState;
use acacia_loader::AssetServer;
use acacia_node::NodeDimension;
use std::num::NonZeroU64;
use std::time::Duration;

use crate::test_node_assets as node_assets;

fn push(app: &App, peer: ConnectionId, message: ReplicationMessage) {
    app.world
        .resource::<ReplicationBridgeSession>()
        .push_inbound(peer, &encode_replication_message(&message).unwrap())
        .unwrap();
}

#[test]
fn asset_loading_holds_completion_and_later_snapshots_without_blocking_other_peers() {
    let peer = ConnectionId(7);
    let other = ConnectionId(8);
    let mut server = empty_metadata_app(SessionRole::Server);
    let mut client = empty_metadata_app(SessionRole::Client);
    for app in [&server, &client] {
        app.world
            .resource::<ReplicationBridgeSession>()
            .connect_peer(other)
            .unwrap();
    }
    replication_apply(&mut server.world);
    readiness::transfer(&server, &client);
    replication_apply(&mut client.world);
    let file = node_assets::file();
    let sources = [file.nodes[0].id, file.nodes[1].id];
    let (asset, handle) = node_assets::install(&mut client.world, file, true);
    let ids = [NetworkEntityId::new(17).unwrap(), NetworkEntityId::new(18).unwrap()];
    let nodes = ids
        .iter()
        .enumerate()
        .map(|(index, id)| {
            let mut node = ReplicatedNode::new(*id, NodeDimension::General);
            node.source = Some(ReplicatedNodeSource {
                asset,
                source_node: sources[index],
                instance_root: ids[0],
            });
            node.parent = (index == 1).then_some(ids[0]);
            node
        })
        .collect();
    let initial = SnapshotBatch::new(
        NonZeroU64::MIN,
        Default::default(),
        ids.to_vec(),
        vec![],
        vec![],
        vec![],
    )
    .unwrap()
    .with_nodes(nodes)
    .unwrap();
    let second = NonZeroU64::new(2).unwrap();
    push(&client, peer, ReplicationMessage::Snapshot(initial));
    push(
        &client,
        peer,
        ReplicationMessage::Snapshot(
            SnapshotBatch::new(second, Default::default(), vec![], vec![], vec![], vec![]).unwrap(),
        ),
    );
    push(&client, peer, ReplicationMessage::InitialStateComplete(Some(second)));
    push(&client, other, ReplicationMessage::InitialStateComplete(None));
    replication_apply(&mut client.world);
    replication_emit(&mut client.world);
    assert_eq!(handle.state(), AssetState::Loading);
    let status = client.world.resource::<ReplicationStatus>();
    assert!(!status.peer_ready(peer));
    assert!(status.peer_ready(other));
    assert_eq!(status.terminal_disconnects(), 0);
    drop(status);
    assert_eq!(client.world.resource::<ClientReplication>().last_applied(peer), None);
    assert_eq!(client.world.alive_count(), 0);
    client.world.resource::<AssetServer>().process_dependencies();
    replication_apply(&mut client.world);
    replication_emit(&mut client.world);
    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(client.world.alive_count(), 2);
    assert_eq!(
        client.world.resource::<ClientReplication>().last_applied(peer),
        Some(second)
    );
    assert!(client.world.resource::<ReplicationStatus>().peer_ready(peer));
    assert!(
        !client
            .world
            .resource::<ReplicationRuntimeState>()
            .pending_assets
            .contains(peer)
    );
    client
        .world
        .resource::<ReplicationBridgeSession>()
        .disconnect_peer(peer);
    replication_apply(&mut client.world);
    assert_eq!(client.world.alive_count(), 0);
    assert!(client.world.resource::<ReplicationStatus>().peer_ready(other));
}

fn waiting(peer: u64, payload: Vec<u8>) -> WaitingBatch {
    WaitingBatch {
        batch: ReplicationBridgeBatch {
            peer: ConnectionId(peer),
            payload,
        },
        since: Instant::now(),
    }
}

#[test]
fn waiting_assets_enforce_budgets_timeout_and_release_peer_capacity() {
    let mut pending = PendingAssets::default();
    for index in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
        pending.push(waiting(7, vec![index as u8])).unwrap();
    }
    assert!(pending.push(waiting(7, vec![])).is_err());
    pending.push(waiting(8, vec![255])).unwrap();
    pending.remove_peer(ConnectionId(7));
    assert!(!pending.contains(ConnectionId(7)));
    assert!(pending.contains(ConnectionId(8)));
    pending
        .push(waiting(7, vec![0; MAX_REPLICATION_BRIDGE_BYTES_PER_PEER]))
        .unwrap();
    assert!(pending.push(waiting(7, vec![1])).is_err());
    let queued = pending.drain();
    assert_eq!(queued.len(), 2);
    assert_eq!(queued[0].batch.peer, ConnectionId(8));
    assert_eq!(queued[1].batch.peer, ConnectionId(7));
    assert!(!pending.contains(ConnectionId(7)));
    let mut expired = waiting(7, vec![]);
    expired.since -= Duration::from_secs(91);
    assert!(pending.push(expired).unwrap_err().contains("timed out"));
    pending
        .push(waiting(7, vec![0; MAX_REPLICATION_BRIDGE_BYTES_PER_PEER]))
        .unwrap();
    pending.clear();
    pending
        .push(waiting(7, vec![0; MAX_REPLICATION_BRIDGE_BYTES_PER_PEER]))
        .unwrap();
}
