use acacia_app::App;
use acacia_core::Resource;
use acacia_ecs::{Phase, World};

use super::{
    ECS_IR_APPLY_SET, ECS_IR_EMIT_SET, MAX_REPLICATION_BRIDGE_BATCHES, ReplicationBridgeError,
    ReplicationBridgeRole, ReplicationBridgeSession,
};
use crate::core::channel::ChannelKind;
use crate::core::error::NetError;
use crate::core::message::MessageTypeId;
use crate::core::net::{NetworkSession, SessionGeneration, SessionRole, SessionState};
use crate::core::runtime::{RawInboxEntry, RawInboxQueue};

const RECEIVE_SET: &str = "net_replication_transport_receive";
const SEND_SET: &str = "net_replication_transport_send";

pub(crate) fn message_type_id() -> MessageTypeId {
    MessageTypeId::from_path("acacia::internal", "EcsReplicationBatch")
}

#[derive(Default)]
struct NativeReplicationTransport {
    inbox: Option<RawInboxQueue>,
    owned: Option<(SessionGeneration, u64)>,
    pending: Option<RawInboxEntry>,
}

impl Resource for NativeReplicationTransport {}

pub(crate) fn install(app: &mut App) {
    app.add_resource(NativeReplicationTransport::default());
    attach(&mut app.world);
    app.add_exclusive_system_to_set(Phase::EarlyUpdate, RECEIVE_SET, |world| run(world, false));
    app.add_exclusive_system_to_set(Phase::LateUpdate, SEND_SET, |world| run(world, true));
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, "net_drain", RECEIVE_SET);
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, RECEIVE_SET, ECS_IR_APPLY_SET);
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, RECEIVE_SET, "script_network_pump");
    app.schedule
        .configure_set_order(Phase::LateUpdate, ECS_IR_EMIT_SET, SEND_SET);
    app.schedule
        .configure_set_order(Phase::LateUpdate, SEND_SET, "net_flush");
}

pub(crate) fn attach(world: &mut World) {
    let Some(mut transport) = world.remove_resource::<NativeReplicationTransport>() else {
        return;
    };
    if let Some(net) = world.get_resource::<NetworkSession>() {
        if transport.inbox.is_none() {
            let id = message_type_id();
            net.register_raw_send(id, ChannelKind::ReliableOrdered)
                .expect("script transport registration");
            let inbox = net
                .register_raw_recv(id, ChannelKind::ReliableOrdered)
                .expect("script replication has one transport consumer");
            inbox.lock().unwrap().lossless = true;
            transport.inbox = Some(inbox);
        }
    }
    world.insert_resource(transport);
}

fn run(world: &mut World, outbound: bool) {
    let Some(mut transport) = world.remove_resource::<NativeReplicationTransport>() else {
        return;
    };
    let result = match (
        world.get_resource::<NetworkSession>(),
        world.get_resource::<ReplicationBridgeSession>(),
    ) {
        (Some(net), Some(bridge)) => transport.step(&net, &bridge, outbound),
        _ => Ok(()),
    };
    world.insert_resource(transport);
    if let Err(error) = result {
        tracing::warn!(%error, "script replication transport update failed");
    }
}

fn bridge_error(error: ReplicationBridgeError) -> NetError {
    NetError::Transport(error.to_string())
}

impl NativeReplicationTransport {
    fn synchronize(
        &mut self,
        net: &NetworkSession,
        bridge: &ReplicationBridgeSession,
    ) -> Result<bool, NetError> {
        let status = net.status();
        let current = bridge.status();
        if self
            .owned
            .is_some_and(|(_, generation)| generation != current.generation)
        {
            self.owned = None;
            self.pending = None;
            net.stop()?;
            return Err(NetError::Transport(
                "world replication transport changed during a native session".into(),
            ));
        }
        let role = match (status.role, status.state) {
            (_, SessionState::Stopped | SessionState::Stopping) | (SessionRole::Offline, _) => {
                ReplicationBridgeRole::Offline
            }
            (SessionRole::Client, _) => ReplicationBridgeRole::Client,
            (SessionRole::Server, _) => ReplicationBridgeRole::Server,
            (SessionRole::Host, _) => ReplicationBridgeRole::Host,
        };
        if role == ReplicationBridgeRole::Offline {
            if self.owned.take().is_some() {
                bridge.restart(role).map_err(bridge_error)?;
                self.pending = None;
                if let Some(inbox) = &self.inbox {
                    let mut inbox = inbox.lock().unwrap();
                    while inbox.pop_front().is_some() {}
                }
            }
            return Ok(false);
        }
        if self.owned.is_none() && current.role != ReplicationBridgeRole::Offline {
            net.stop()?;
            return Err(NetError::Transport(
                "world replication already has an active transport".into(),
            ));
        }
        if self
            .owned
            .is_none_or(|(generation, _)| generation != status.generation)
        {
            let generation = bridge.restart(role).map_err(bridge_error)?;
            self.owned = Some((status.generation, generation));
            self.pending = None;
        }
        let connected = net.connections();
        for peer in bridge.peers() {
            if !connected.contains(&peer) {
                bridge.disconnect_peer(peer);
            }
        }
        if !connected.is_empty() {
            bridge
                .bind_local_client(
                    (role == ReplicationBridgeRole::Client)
                        .then(|| net.authoritative_client_id())
                        .flatten(),
                )
                .map_err(bridge_error)?;
        }
        for peer in connected {
            match bridge.connect_peer(peer) {
                Ok(_) | Err(ReplicationBridgeError::DisconnectPending) => {}
                Err(error) => return Err(bridge_error(error)),
            }
        }
        Ok(true)
    }

    fn step(
        &mut self,
        net: &NetworkSession,
        bridge: &ReplicationBridgeSession,
        outbound: bool,
    ) -> Result<(), NetError> {
        if !self.synchronize(net, bridge)? {
            return Ok(());
        }
        if outbound {
            self.send(net, bridge)
        } else {
            self.receive(bridge)
        }
    }

    fn receive(&mut self, bridge: &ReplicationBridgeSession) -> Result<(), NetError> {
        let Some(inbox) = &self.inbox else {
            return Ok(());
        };
        let count = (inbox.lock().unwrap().len() + usize::from(self.pending.is_some()))
            .min(MAX_REPLICATION_BRIDGE_BATCHES);
        for _ in 0..count {
            let entry = self
                .pending
                .take()
                .or_else(|| inbox.lock().unwrap().pop_front());
            let Some((peer, channel, payload)) = entry else {
                break;
            };
            if !bridge.peers().contains(&peer) {
                continue;
            }
            if channel != ChannelKind::ReliableOrdered {
                bridge.request_disconnect(peer).map_err(bridge_error)?;
                continue;
            }
            match bridge.push_inbound(peer, &payload) {
                Ok(()) => {}
                Err(
                    ReplicationBridgeError::QueueCapacity
                    | ReplicationBridgeError::ByteCapacity
                    | ReplicationBridgeError::PeerQueueCapacity
                    | ReplicationBridgeError::PeerByteCapacity,
                ) => {
                    self.pending = Some((peer, channel, payload));
                    break;
                }
                Err(
                    ReplicationBridgeError::UnknownPeer | ReplicationBridgeError::DisconnectPending,
                ) => {}
                Err(error) => return Err(bridge_error(error)),
            }
        }
        Ok(())
    }

    fn send(
        &mut self,
        net: &NetworkSession,
        bridge: &ReplicationBridgeSession,
    ) -> Result<(), NetError> {
        for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES {
            let Some(lease) = bridge.lease_disconnect_request().map_err(bridge_error)? else {
                break;
            };
            let result = net.disconnect(lease.peer);
            let accepted = result.is_ok() || matches!(result, Err(NetError::NotConnected));
            bridge
                .complete_disconnect_request(lease.id, accepted)
                .map_err(bridge_error)?;
            if !accepted {
                break;
            }
        }
        for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES {
            let Some(length) = bridge.next_outbound_len().map_err(bridge_error)? else {
                break;
            };
            let mut payload = vec![0; length];
            let Some(lease) = bridge
                .lease_outbound_into(&mut payload)
                .map_err(bridge_error)?
            else {
                break;
            };
            match net.send_raw(
                lease.peer,
                message_type_id(),
                ChannelKind::ReliableOrdered,
                &payload,
            ) {
                Ok(()) => bridge
                    .complete_outbound(lease.id, true)
                    .map_err(bridge_error)?,
                Err(NetError::Backpressure) => {
                    bridge
                        .complete_outbound(lease.id, false)
                        .map_err(bridge_error)?;
                    break;
                }
                Err(_) => {
                    bridge
                        .complete_outbound(lease.id, true)
                        .map_err(bridge_error)?;
                    bridge
                        .request_disconnect(lease.peer)
                        .map_err(bridge_error)?;
                }
            }
        }
        Ok(())
    }
}
