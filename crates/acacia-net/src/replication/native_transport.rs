use std::sync::{Arc, Mutex};

use acacia_app::App;
use acacia_core::Resource;
use acacia_ecs::{Phase, World};

use super::{
    MAX_REPLICATION_BRIDGE_BATCHES, REPLICATION_APPLY_SET, REPLICATION_EMIT_SET, ReplicationBridgeError,
    ReplicationBridgeSession,
};
use crate::core::channel::ChannelKind;
use crate::core::error::NetError;
use crate::core::message::MessageTypeId;
use crate::core::net::{NetSession, SessionGeneration, SessionRole, SessionState, SessionStatus};
use crate::core::runtime::{RawInboxEntry, RawInboxQueue};

const RECEIVE_SET: &str = "net_replication_transport_receive";
const SEND_SET: &str = "net_replication_transport_send";

pub(crate) fn message_type_id() -> MessageTypeId {
    MessageTypeId::from_path("acacia::internal", "EcsReplicationBatch")
}

#[derive(Default)]
struct NativeReplicationTransport {
    inbox: Option<RawInboxQueue>,
    link: Arc<Mutex<SessionLink>>,
}

impl Resource for NativeReplicationTransport {}

/// The native session that drives the world's bridge.
#[derive(Default)]
struct SessionLink {
    /// The session's generation, and the one its start gave the bridge.
    owned: Option<(SessionGeneration, u64)>,
    pending: Option<RawInboxEntry>,
}

impl SessionLink {
    fn follow(&mut self, session: SessionStatus, bridge: &ReplicationBridgeSession) -> Result<(), NetError> {
        if self
            .owned
            .is_none_or(|(generation, _)| generation != session.generation)
        {
            let generation = bridge.restart(session.role).map_err(bridge_error)?;
            self.owned = Some((session.generation, generation));
            self.pending = None;
        }
        Ok(())
    }

    fn lost(&self, bridge: &ReplicationBridgeSession) -> bool {
        self.owned
            .is_some_and(|(_, generation)| generation != bridge.status().generation)
    }

    fn is_taken(&self, bridge: &ReplicationBridgeSession) -> bool {
        self.owned.is_none() && bridge.status().role != SessionRole::Offline
    }
}

/// Gives the bridge the role of a session as it starts, so a script acts with
/// that role from the call that started it.
pub(crate) struct SessionStartLink {
    bridge: ReplicationBridgeSession,
    link: Arc<Mutex<SessionLink>>,
}

impl SessionStartLink {
    /// Leaves a bridge that something else drives, and one that refuses the
    /// session: the transport's next step meets the same and reports it.
    pub(crate) fn started(&self, session: SessionStatus) {
        let mut link = self.link.lock().unwrap();
        if session.role != SessionRole::Offline && !link.lost(&self.bridge) && !link.is_taken(&self.bridge) {
            let _ = link.follow(session, &self.bridge);
        }
    }
}

pub(crate) fn install(app: &mut App) {
    app.add_resource(NativeReplicationTransport::default());
    attach(&mut app.world);
    app.add_exclusive_system_to_set(Phase::EarlyUpdate, RECEIVE_SET, |world| run(world, false));
    app.add_exclusive_system_to_set(Phase::LateUpdate, SEND_SET, |world| run(world, true));
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, "net_drain", RECEIVE_SET);
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, RECEIVE_SET, REPLICATION_APPLY_SET);
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, RECEIVE_SET, "script_network_pump");
    app.schedule
        .configure_set_order(Phase::LateUpdate, REPLICATION_EMIT_SET, SEND_SET);
    app.schedule
        .configure_set_order(Phase::LateUpdate, SEND_SET, "net_flush");
}

pub(crate) fn attach(world: &mut World) {
    let Some(mut transport) = world.remove_resource::<NativeReplicationTransport>() else {
        return;
    };
    let bridge = world
        .get_resource::<ReplicationBridgeSession>()
        .map(|bridge| bridge.clone());
    if let Some(mut net) = world.get_resource_mut::<NetSession>()
        && let Some(bridge) = bridge
        && transport.inbox.is_none()
    {
        let id = message_type_id();
        net.register_raw_send(id, ChannelKind::ReliableOrdered)
            .expect("script transport registration");
        let inbox = net
            .register_raw_recv(id, ChannelKind::ReliableOrdered)
            .expect("script replication has one transport consumer");
        inbox.lock().unwrap().lossless = true;
        transport.inbox = Some(inbox);
        net.replication = Some(SessionStartLink {
            bridge,
            link: transport.link.clone(),
        });
    }
    world.insert_resource(transport);
}

fn run(world: &mut World, outbound: bool) {
    let Some(mut transport) = world.remove_resource::<NativeReplicationTransport>() else {
        return;
    };
    let result = match (
        world.get_resource::<NetSession>(),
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
    fn synchronize(&mut self, net: &NetSession, bridge: &ReplicationBridgeSession) -> Result<bool, NetError> {
        let mut link = self.link.lock().unwrap();
        let status = net.status();
        if link.lost(bridge) {
            *link = SessionLink::default();
            net.stop()?;
            return Err(NetError::Transport(
                "world replication transport changed during a native session".into(),
            ));
        }
        let role = if matches!(status.state, SessionState::Stopped | SessionState::Stopping) {
            SessionRole::Offline
        } else {
            status.role
        };
        if role == SessionRole::Offline {
            if link.owned.take().is_some() {
                bridge.restart(role).map_err(bridge_error)?;
                link.pending = None;
                if let Some(inbox) = &self.inbox {
                    let mut inbox = inbox.lock().unwrap();
                    while inbox.pop_front().is_some() {}
                }
            }
            return Ok(false);
        }
        if link.is_taken(bridge) {
            net.stop()?;
            return Err(NetError::Transport(
                "world replication already has an active transport".into(),
            ));
        }
        link.follow(status, bridge)?;
        let connected = net.connections();
        for peer in bridge.peers() {
            if !connected.contains(&peer) {
                bridge.disconnect_peer(peer);
            }
        }
        if !connected.is_empty() {
            let local_client = (role == SessionRole::Client)
                .then(|| net.authoritative_client_id())
                .flatten();
            // A client has its identity before the session lists its connection.
            // Without one the link has ended: the driver still closes the
            // transport, and the session hears of it at a later drain.
            if role == SessionRole::Client && local_client.is_none() {
                return Ok(false);
            }
            bridge.bind_local_client(local_client).map_err(bridge_error)?;
        }
        for peer in connected {
            match bridge.connect_peer(peer) {
                Ok(_) | Err(ReplicationBridgeError::DisconnectPending) => {}
                Err(error) => return Err(bridge_error(error)),
            }
        }
        Ok(true)
    }

    fn step(&mut self, net: &NetSession, bridge: &ReplicationBridgeSession, outbound: bool) -> Result<(), NetError> {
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
        let mut link = self.link.lock().unwrap();
        let count =
            (inbox.lock().unwrap().len() + usize::from(link.pending.is_some())).min(MAX_REPLICATION_BRIDGE_BATCHES);
        for _ in 0..count {
            let entry = link.pending.take().or_else(|| inbox.lock().unwrap().pop_front());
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
                    link.pending = Some((peer, channel, payload));
                    break;
                }
                Err(ReplicationBridgeError::UnknownPeer | ReplicationBridgeError::DisconnectPending) => {}
                Err(error) => return Err(bridge_error(error)),
            }
        }
        Ok(())
    }

    fn send(&mut self, net: &NetSession, bridge: &ReplicationBridgeSession) -> Result<(), NetError> {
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
            let Some(lease) = bridge.lease_outbound_into(&mut payload).map_err(bridge_error)? else {
                break;
            };
            match net.send_raw(lease.peer, message_type_id(), ChannelKind::ReliableOrdered, &payload) {
                Ok(()) => bridge.complete_outbound(lease.id, true).map_err(bridge_error)?,
                Err(NetError::Backpressure) => {
                    bridge.complete_outbound(lease.id, false).map_err(bridge_error)?;
                    break;
                }
                Err(_) => {
                    bridge.complete_outbound(lease.id, true).map_err(bridge_error)?;
                    bridge.request_disconnect(lease.peer).map_err(bridge_error)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/replication/native_transport.rs"]
mod tests;
